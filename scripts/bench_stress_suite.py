#!/usr/bin/env python3
"""
laser-guard Comprehensive Bench-Test & Real-World CNC Simulation Harness.

Runs adversarial dialect tests, closed-form geometry checks, real Linux PTY
GRBL serial controller simulations (normal, ALARM fault, SIGINT E-stop,
pre-flight block, timeout), 50k/100k-block industrial nest benchmarks,
isolated thumb-drive portable/sync tests, real-PTY TUI stress tests,
and a live GUI startup smoke test.

Writes full live telemetry to a JSON report file for inspection.
"""

import json
import math
import os
import pty
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import termios
import threading
import time
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
BUNDLE_DIR = REPO_ROOT / "dist" / "laser-guard-portable"
RESULTS_PATH = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else REPO_ROOT / "dist" / "bench_results.json"
)


class BenchRunner:
    def __init__(self):
        self.results = []
        self.started_at = time.time()

    def record(self, category, name, passed, duration_s, details):
        entry = {
            "category": category,
            "name": name,
            "passed": bool(passed),
            "duration_s": round(duration_s, 4),
            "details": details,
        }
        self.results.append(entry)
        tag = "PASS" if passed else "FAIL"
        print(f"[{tag}] {category} :: {name} ({duration_s:.3f}s)")
        if not passed:
            print(f"       DETAILS: {json.dumps(details, indent=2)}")

    def run_test(self, category, name, fn):
        t0 = time.perf_counter()
        try:
            details = fn()
            self.record(category, name, True, time.perf_counter() - t0, details)
        except Exception as exc:
            self.record(
                category,
                name,
                False,
                time.perf_counter() - t0,
                {"error": repr(exc), "message": str(exc)},
            )

    def save(self, path: Path):
        passed_count = sum(1 for r in self.results if r["passed"])
        failed_count = len(self.results) - passed_count
        payload = {
            "total": len(self.results),
            "passed": passed_count,
            "failed": failed_count,
            "total_duration_s": round(time.time() - self.started_at, 3),
            "results": self.results,
        }
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(payload, indent=2))
        return payload


def run_cmd(cmd, cwd=None, timeout=30):
    t0 = time.perf_counter()
    proc = subprocess.run(
        cmd,
        cwd=cwd,
        capture_output=True,
        text=True,
        timeout=timeout,
    )
    elapsed = time.perf_counter() - t0
    return proc.returncode, proc.stdout, proc.stderr, elapsed


def configure_raw_pty(fd):
    attrs = termios.tcgetattr(fd)
    attrs[0] = 0  # iflag
    attrs[1] = 0  # oflag
    attrs[3] = 0  # lflag (no echo, no canonical)
    termios.tcsetattr(fd, termios.TCSANOW, attrs)


def main():
    if not (BUNDLE_DIR / "lg-cli").exists():
        print(f"ERROR: Bundle missing at {BUNDLE_DIR}. Run scripts/package-portable.sh first.")
        sys.exit(2)

    runner = BenchRunner()
    work_tmp = Path(tempfile.mkdtemp(prefix="lg_bench_"))
    try:
        # Copy portable bundle to isolated temp dir (simulating external USB mount)
        sim_usb = work_tmp / "usb_laser_guard"
        shutil.copytree(BUNDLE_DIR, sim_usb)
        cli = str(sim_usb / "lg-cli")
        gui = str(sim_usb / "lg-gui")

        # ------------------------------------------------------------------
        # 1. ISOLATED PORTABLE MODE + OFFLINE/ONLINE SYNC LIFECYCLE
        # ------------------------------------------------------------------
        def test_portable_isolation():
            rc, out, err, dt = run_cmd([cli, "status", "--force-offline"], cwd=str(work_tmp))
            assert rc == 0, f"rc={rc}, err={err}"
            assert "Portable Mode: ACTIVE" in out, out
            assert str(sim_usb) in out, f"expected {sim_usb} in {out}"
            assert "Runtime Mode:  OFFLINE" in out, out
            return {"elapsed_s": round(dt, 4), "root": str(sim_usb)}

        runner.run_test("portable", "isolated_usb_root_detection", test_portable_isolation)

        def test_offline_queue_and_online_sync():
            # Run 10 offline audits using short portable profile names from cwd=work_tmp
            for i in range(10):
                rc, out, err, _ = run_cmd(
                    [
                        cli,
                        "check",
                        str(sim_usb / "fixtures" / "fusion360_30kw_flange.nc"),
                        "-p",
                        "laser_sys1_30kw.toml",
                        "--force-offline",
                    ],
                    cwd=str(work_tmp),
                )
                assert rc == 0, f"iter {i}: rc={rc}, err={err}"
                time.sleep(0.005)  # distinct ms timestamps

            rc, out, _, _ = run_cmd([cli, "status", "--force-offline"], cwd=str(work_tmp))
            assert rc == 0 and "Pending Sync:  10 queued audit log(s)" in out, out

            # Sync MUST refuse while offline
            rc_off, _, err_off, _ = run_cmd([cli, "sync", "--force-offline"], cwd=str(work_tmp))
            assert rc_off != 0 and "Cannot sync while in [OFFLINE]" in err_off, (rc_off, err_off)

            # Sync MUST succeed while online and move all 10 files
            rc_on, out_on, err_on, _ = run_cmd([cli, "sync", "--force-online"], cwd=str(work_tmp))
            assert rc_on == 0 and "flushed 10 queued audit log(s)" in out_on, (rc_on, out_on, err_on)

            rc_after, out_after, _, _ = run_cmd([cli, "status", "--force-online"], cwd=str(work_tmp))
            assert rc_after == 0 and "Pending Sync:  0 queued audit log(s)" in out_after, out_after
            synced_files = list((sim_usb / "logs" / "synced").glob("*.json"))
            assert len(synced_files) == 10, f"expected 10 synced files, got {len(synced_files)}"
            return {"queued": 10, "flushed": 10}

        runner.run_test("portable", "offline_queue_refuse_and_online_sync", test_offline_queue_and_online_sync)

        def test_cutchart_matrix():
            queries = [
                (6, "Mild Steel", "6"),
                (30, "Mild Steel", "12"),
                (6, "Stainless 304", "3"),
                (30, "304", "20"),
                (6, "Aluminum", "4.5"),
                (30, "6061", "10"),
            ]
            for kw, mat, thk in queries:
                rc, out, err, _ = run_cmd(
                    [cli, "cutchart", "--power", str(kw), "--material", mat, "--thickness", thk, "--force-offline"],
                    cwd=str(work_tmp),
                )
                assert rc == 0, f"{kw}kW {mat} {thk}mm failed: {err}"
                assert "[OFFLINE]" in out, out
            return {"queries_verified": len(queries)}

        runner.run_test("portable", "embedded_cutchart_matrix", test_cutchart_matrix)

        # ------------------------------------------------------------------
        # 2. ADVERSARIAL & REAL-WORLD DIALECT EDGE CASES
        # ------------------------------------------------------------------
        def write_nc(name, content_bytes):
            p = work_tmp / name
            p.write_bytes(content_bytes)
            return p

        def test_windows_crlf_and_utf8_bom():
            # Real Windows Fusion 360 / SolidWorks files often have UTF-8 BOM + CRLF!
            content = (
                "\ufeff"
                "; Windows BOM + CRLF test\r\n"
                "G21\r\n"
                "G90\r\n"
                "G28\r\n"
                "M8\r\n"
                "G0 X100.0 Y100.0 Z2.0\r\n"
                "M3 S4000\r\n"
                "G1 X250.0 Y100.0 F5000\r\n"
                "M5\r\n"
                "M9\r\n"
                "M30\r\n"
            ).encode("utf-8")
            nc = write_nc("win_bom_crlf.nc", content)
            rc, out, err, _ = run_cmd(
                [cli, "check", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--json", "--force-offline"],
                cwd=str(work_tmp),
            )
            assert rc == 0, f"BOM+CRLF failed rc={rc}: err={err} out={out[:300]}"
            data = json.loads(out)
            assert data["passed"] is True and data["error_count"] == 0, data
            assert abs(data["telemetry"]["cut_distance_mm"] - 150.0) < 1e-3, data["telemetry"]
            return {"cut_mm": data["telemetry"]["cut_distance_mm"], "blocks": data["telemetry"]["total_blocks"]}

        runner.run_test("dialect", "windows_utf8_bom_and_crlf", test_windows_crlf_and_utf8_bom)

        def test_lowercase_and_compact_no_spaces():
            content = (
                "g21g90\n"
                "m8\n"
                "g00x50.5y50.5z2.0\n"
                "m03s3500\n"
                "g01x150.5y50.5f4500\n"
                "x150.5y150.5\n"
                "m05\n"
                "m09\n"
                "m30\n"
            ).encode("utf-8")
            nc = write_nc("lowercase_compact.nc", content)
            rc, out, err, _ = run_cmd(
                [cli, "check", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--json", "--force-offline"],
                cwd=str(work_tmp),
            )
            assert rc == 0, f"lowercase compact failed rc={rc}: err={err}"
            data = json.loads(out)
            assert data["passed"] is True and data["error_count"] == 0, data
            assert abs(data["telemetry"]["cut_distance_mm"] - 200.0) < 1e-3, data["telemetry"]
            return {"cut_mm": data["telemetry"]["cut_distance_mm"]}

        runner.run_test("dialect", "lowercase_and_no_space_words", test_lowercase_and_compact_no_spaces)

        def test_four_direction_arc_bulge_catches():
            # Test arc bulges past +X (>1524), -X (<0), +Y (>3048), -Y (<0)
            cases = [
                ("+X", "G0 X1500 Y500\nM3 S3000\nG3 X1500 Y600 I0 J50 F4000\n", "1550.00"),
                ("-X", "G0 X20 Y600\nM3 S3000\nG3 X20 Y500 I0 J-50 F4000\n", "-30.00"),
                ("+Y", "G0 X500 Y3020\nM3 S3000\nG2 X600 Y3020 I50 J0 F4000\n", "3070.00"),
                ("-Y", "G0 X600 Y20\nM3 S3000\nG2 X500 Y20 I-50 J0 F4000\n", "-30.00"),
            ]
            caught = {}
            for label, body, expected_coord in cases:
                nc = write_nc(f"bulge_{label}.nc", f"G21 G90\nM8\n{body}M5\nM9\nM30\n".encode())
                rc, out, err, _ = run_cmd(
                    [cli, "check", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--json", "--force-offline"],
                    cwd=str(work_tmp),
                )
                assert rc == 1, f"{label} bulge should fail (rc=1), got rc={rc}, err={err}"
                data = json.loads(out)
                msgs = [v["message"] for v in data["violations"]]
                assert any(expected_coord in m for m in msgs), f"{label}: expected {expected_coord} in {msgs}"
                caught[label] = expected_coord
            return {"bulges_caught": caught}

        runner.run_test("dialect", "four_direction_arc_bulge_oob", test_four_direction_arc_bulge_catches)

        def test_negative_power_zero_feed_and_z_crash():
            content = (
                "G21 G90\n"
                "M8\n"
                "G0 X100 Y100 Z260.0\n"  # Z > 200 OOB
                "M3 S-500\n"             # negative power!
                "G1 X200 Y100 F0\n"      # zero feedrate!
                "M3 S3000\n"
                "G1 X300 Y100 F-1000\n"  # negative feedrate!
                "M5\nM9\nM30\n"
            ).encode()
            nc = write_nc("neg_edge.nc", content)
            rc, out, err, _ = run_cmd(
                [cli, "check", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--json", "--force-offline"],
                cwd=str(work_tmp),
            )
            assert rc == 1, f"expected rc=1, got {rc} err={err}"
            data = json.loads(out)
            rules = [v["rule"] for v in data["violations"]]
            assert "travel_envelope_violation" in rules, rules
            assert "laser_on_without_feedrate" in rules, rules
            assert "power_limit_exceeded" in rules, rules
            assert "feedrate_exceeded" in rules, rules
            return {"error_count": data["error_count"], "rules": rules}

        runner.run_test("dialect", "negative_power_zero_feed_z_crash", test_negative_power_zero_feed_and_z_crash)

        def test_empty_comment_only_and_malformed_no_panic():
            for name, body in [
                ("empty.nc", b""),
                ("comments_only.nc", b"; just comments\n(another comment)\n\n"),
                ("malformed.nc", b"G21\n@@@###$$$ GARBAGE\nG1 X10\n"),
            ]:
                nc = write_nc(name, body)
                rc, out, err, _ = run_cmd(
                    [cli, "check", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--force-offline"],
                    cwd=str(work_tmp),
                )
                assert rc in (0, 1, 2), f"{name}: unexpected rc={rc}"
                assert "panicked at" not in err, f"{name}: PANIC detected: {err}"
            return {"tested": ["empty.nc", "comments_only.nc", "malformed.nc"]}

        runner.run_test("dialect", "empty_comment_and_malformed_no_panic", test_empty_comment_only_and_malformed_no_panic)

        def test_autofix_reduces_violations():
            # Create a file with fixable violations only (over-power, over-feed, laser-on-rapid, missing framing)
            raw = "M8\nG0 X100 Y100\nM3 S9000\nG1 X200 Y100 F55000\nG0 X300 Y100\n"
            nc = write_nc("fixable.nc", raw.encode())
            rc_fix, out_fix, err_fix, _ = run_cmd(
                [cli, "fix", str(nc), "-p", "laser_sys2_6kw_hybrid.toml", "--force-offline"],
                cwd=str(work_tmp),
            )
            assert rc_fix == 0, err_fix
            assert "M3 S6000" in out_fix, out_fix
            assert "F40000" in out_fix, out_fix
            assert "+ M5" in out_fix, out_fix
            assert "+ G21" in out_fix and "+ G90" in out_fix and "+ M30" in out_fix, out_fix
            return {"fixes_verified": True}

        runner.run_test("dialect", "deterministic_autofix_coverage", test_autofix_reduces_violations)

        # ------------------------------------------------------------------
        # 3. REAL-PTY VIRTUAL GRBL SERIAL CONTROLLER SIMULATIONS
        # ------------------------------------------------------------------
        def run_pty_serial_sim(nc_path, profile_name, mode, force=False):
            """
            mode:
              - "normal": reply ok\n to every line
              - "alarm_on_5": reply ok\n for 4 lines, then ALARM:1 on line 5
              - "estop_sigint": stall on line 4, send SIGINT, collect M5 + 0x21 + 0x18
              - "preflight_block": invalid file, assert 0 bytes written to PTY
              - "timeout": never reply, verify clean timeout + M5
            """
            master_fd, slave_fd = pty.openpty()
            configure_raw_pty(master_fd)
            configure_raw_pty(slave_fd)
            slave_name = os.ttyname(slave_fd)

            rx_lines = []
            rx_raw = bytearray()
            stop_sim = threading.Event()
            reached_line_4 = threading.Event()

            def grbl_controller():
                buf = bytearray()
                line_count = 0
                while not stop_sim.is_set():
                    r, _, _ = select.select([master_fd], [], [], 0.05)
                    if not r:
                        continue
                    try:
                        chunk = os.read(master_fd, 4096)
                    except OSError:
                        break
                    if not chunk:
                        break
                    rx_raw.extend(chunk)
                    buf.extend(chunk)
                    while b"\n" in buf:
                        raw_line, _, rest = buf.partition(b"\n")
                        buf = bytearray(rest)
                        decoded = raw_line.decode("utf-8", errors="replace").strip()
                        rx_lines.append(decoded)
                        line_count += 1
                        if mode == "normal":
                            time.sleep(0.002)
                            os.write(master_fd, b"ok\n")
                        elif mode == "alarm_on_5":
                            if line_count < 5:
                                os.write(master_fd, b"ok\n")
                            elif line_count == 5:
                                os.write(master_fd, b"ALARM:1 (Hard limit triggered)\n")
                        elif mode == "estop_sigint":
                            if line_count < 4:
                                os.write(master_fd, b"ok\n")
                            elif line_count == 4:
                                reached_line_4.set()
                                # Stall waiting to simulate slow laser cut
                        elif mode == "timeout":
                            # Never respond to simulate hung controller
                            pass

            sim_thread = threading.Thread(target=grbl_controller, daemon=True)
            sim_thread.start()

            cmd = [
                cli,
                "stream",
                str(nc_path),
                "-p",
                profile_name,
                "--port",
                slave_name,
                "--baud",
                "115200",
                "--force-offline",
            ]
            if force:
                cmd.append("--force")

            proc = subprocess.Popen(
                cmd,
                cwd=str(work_tmp),
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )

            try:
                if mode == "estop_sigint":
                    assert reached_line_4.wait(timeout=5.0), "controller never received line 4"
                    time.sleep(0.15)
                    proc.send_signal(signal.SIGINT)
                out, err = proc.communicate(timeout=15)
            finally:
                time.sleep(0.1)
                stop_sim.set()
                sim_thread.join(timeout=2.0)
                os.close(master_fd)
                os.close(slave_fd)

            return proc.returncode, out, err, rx_lines, bytes(rx_raw)

        def test_pty_normal_stream():
            rc, out, err, rx_lines, _ = run_pty_serial_sim(
                sim_usb / "fixtures" / "fusion360_30kw_flange.nc",
                "laser_sys1_30kw.toml",
                "normal",
            )
            assert rc == 0, f"rc={rc}, err={err}"
            assert "Stream complete" in out, out
            assert len(rx_lines) > 25, f"too few lines sent: {len(rx_lines)}"
            assert all(";" not in l and "(" not in l for l in rx_lines), rx_lines
            assert all(l != "%" and not l.startswith("O1001") for l in rx_lines), rx_lines
            return {"lines_transmitted": len(rx_lines), "first_3": rx_lines[:3], "last_3": rx_lines[-3:]}

        runner.run_test("serial_sim", "live_pty_grbl_normal_stream", test_pty_normal_stream)

        def test_pty_alarm_fault_injection():
            rc, out, err, rx_lines, _ = run_pty_serial_sim(
                sim_usb / "fixtures" / "valid_5x10_bracket.nc",
                "laser_sys2_6kw_hybrid.toml",
                "alarm_on_5",
            )
            assert rc != 0, f"expected non-zero on ALARM, got rc={rc}"
            assert "ALARM:1" in err, err
            assert rx_lines[-1] == "M5", f"expected trailing M5 safety shutoff, got {rx_lines}"
            assert len(rx_lines) == 6, f"expected 5 lines + M5 = 6, got {len(rx_lines)}: {rx_lines}"
            return {"rx_lines": rx_lines}

        runner.run_test("serial_sim", "live_pty_grbl_alarm_halts_and_sends_m5", test_pty_alarm_fault_injection)

        def test_pty_live_sigint_estop():
            rc, out, err, rx_lines, rx_raw = run_pty_serial_sim(
                sim_usb / "fixtures" / "valid_5x10_bracket.nc",
                "laser_sys2_6kw_hybrid.toml",
                "estop_sigint",
            )
            assert rc != 0, f"expected non-zero on E-stop, got rc={rc}"
            assert "E-STOP TRIGGERED" in err, err
            assert b"M5\n" in rx_raw, f"M5 missing in raw PTY bytes: {rx_raw!r}"
            assert b"\x21" in rx_raw, f"GRBL feed-hold 0x21 missing: {rx_raw!r}"
            assert b"\x18" in rx_raw, f"GRBL soft-reset 0x18 missing: {rx_raw!r}"
            return {"rx_lines": rx_lines, "estop_bytes_verified": True}

        runner.run_test("serial_sim", "live_pty_sigint_estop_sequence", test_pty_live_sigint_estop)

        def test_pty_preflight_blocks_zero_bytes():
            rc, out, err, rx_lines, rx_raw = run_pty_serial_sim(
                sim_usb / "fixtures" / "invalid_oob_and_power.nc",
                "laser_sys2_6kw_hybrid.toml",
                "preflight_block",
                force=False,
            )
            assert rc == 1, f"expected rc=1, got {rc}"
            assert len(rx_raw) == 0, f"DANGER: bytes transmitted on failed preflight: {rx_raw!r}"
            return {"bytes_transmitted": 0, "blocked": True}

        runner.run_test("serial_sim", "live_pty_preflight_gate_zero_bytes", test_pty_preflight_blocks_zero_bytes)

        def test_pty_controller_timeout_sends_m5():
            rc, out, err, rx_lines, rx_raw = run_pty_serial_sim(
                sim_usb / "fixtures" / "valid_5x10_bracket.nc",
                "laser_sys2_6kw_hybrid.toml",
                "timeout",
            )
            assert rc != 0, f"expected non-zero on timeout, got {rc}"
            assert b"M5\n" in rx_raw, f"expected M5 on timeout: {rx_raw!r}"
            return {"rx_lines": rx_lines, "m5_sent_on_timeout": True}

        runner.run_test("serial_sim", "live_pty_controller_timeout_sends_m5", test_pty_controller_timeout_sends_m5)

        # ------------------------------------------------------------------
        # 4. HEAVY INDUSTRIAL SCALE & PERFORMANCE STRESS BENCHMARKS
        # ------------------------------------------------------------------
        def test_50k_block_5x20_sheet_nest():
            # 250 nested parts on 5x20 ft (1524 x 6096 mm) 30kW sheet:
            # Each part has rapid + M3 + G4 P0.25 + 1 full circle + 196 linear cuts + M5
            nest_path = work_tmp / "nest_50k_5x20.nc"
            parts_x, parts_y = 10, 25  # 250 parts
            with nest_path.open("w") as f:
                f.write("%\nO9001 (50K BENCHMARK 5x20 SHEET NEST)\n")
                f.write("G21 G90 G91.1\nG28\nM8\n")
                for py in range(parts_y):
                    for px in range(parts_x):
                        ox = 20.0 + px * 145.0
                        oy = 20.0 + py * 235.0
                        f.write(f"G0 X{ox + 20.0:.2f} Y{oy + 20.0:.2f}\n")
                        f.write("M3 S24000\nG4 P0.25\n")
                        f.write("G2 I-10.0 J0.0 F18000\n")
                        # 196 micro-segments along a zigzag perimeter
                        for step in range(1, 197):
                            tx = ox + (step % 100)
                            ty = oy + (step // 100) * 80.0 + 30.0
                            f.write(f"G1 X{tx:.2f} Y{ty:.2f}\n")
                        f.write("M5\n")
                f.write("G0 X0 Y0\nM9\nM30\n%\n")

            rc, out, err, dt = run_cmd(
                [cli, "check", str(nest_path), "-p", "laser_sys1_30kw.toml", "--json", "--force-offline"],
                cwd=str(work_tmp),
                timeout=30,
            )
            assert rc == 0, f"50k nest failed rc={rc}: err={err}"
            data = json.loads(out)
            assert data["passed"] is True and data["error_count"] == 0, data["violations"][:5]
            assert data["telemetry"]["pierce_count"] == 250, data["telemetry"]
            assert abs(data["telemetry"]["total_dwell_sec"] - 62.5) < 1e-4, data["telemetry"]
            assert dt < 2.0, f"50k nest took too long: {dt:.3f}s"
            return {
                "blocks": data["telemetry"]["total_blocks"],
                "segments": len(data.get("segments", [])),
                "pierces": data["telemetry"]["pierce_count"],
                "dwell_sec": round(data["telemetry"]["total_dwell_sec"], 2),
                "elapsed_s": round(dt, 4),
            }

        runner.run_test("stress", "50k_block_5x20_sheet_nest", test_50k_block_5x20_sheet_nest)

        def test_100k_line_audit_speed():
            big_path = work_tmp / "stress_100k.nc"
            with big_path.open("w") as f:
                f.write("G21\nG90\nG28\nM8\nG0 X10 Y10\nM3 S20000\nF15000\n")
                for i in range(1, 100_001):
                    x = 10.0 + (i % 1500)
                    y = 10.0 + ((i * 13) % 6000)
                    f.write(f"G1 X{x:.1f} Y{y:.1f}\n")
                f.write("M5\nM9\nM30\n")

            rc, out, err, dt = run_cmd(
                [cli, "check", str(big_path), "-p", "laser_sys1_30kw.toml", "--force-offline"],
                cwd=str(work_tmp),
                timeout=30,
            )
            assert rc == 0, f"100k stress failed rc={rc}: err={err}"
            assert "PASS" in out, out
            assert dt < 2.0, f"100k audit took too long: {dt:.3f}s"
            return {"lines": 100_010, "elapsed_s": round(dt, 4)}

        runner.run_test("stress", "100k_line_human_audit_speed", test_100k_line_audit_speed)

        # ------------------------------------------------------------------
        # 5. REAL-PTY TUI STRESS & LIVE WAYLAND GUI SMOKE TEST
        # ------------------------------------------------------------------
        def test_tui_pty_stress_5k_lines():
            big_tui = work_tmp / "tui_5k.nc"
            with big_tui.open("w") as f:
                f.write("G21\nG90\nM8\nG0 X10 Y10\nM3 S4000\nF5000\n")
                for i in range(5000):
                    f.write(f"G1 X{10 + (i % 1400):.1f} Y{10 + (i % 2900):.1f}\n")
                f.write("M3 S9000\nG0 X1600 Y3200\nM5\nM9\nM30\n")

            master, slave = pty.openpty()
            env = os.environ.copy()
            env["TERM"] = "xterm-256color"
            p = subprocess.Popen(
                [cli, "tui", str(big_tui), "-p", "laser_sys2_6kw_hybrid.toml", "--force-offline"],
                stdin=slave,
                stdout=slave,
                stderr=slave,
                cwd=str(work_tmp),
                env=env,
            )
            os.close(slave)
            out = bytearray()

            def drain(dur):
                end = time.time() + dur
                while time.time() < end:
                    r, _, _ = select.select([master], [], [], 0.03)
                    if r:
                        try:
                            chunk = os.read(master, 16384)
                            if not chunk:
                                break
                            out.extend(chunk)
                        except OSError:
                            break

            drain(0.35)
            for seq in [b"jjjjj", b"kk", b"n", b"N", b"z", b"z", b"G", b"g", b"q"]:
                os.write(master, seq)
                drain(0.08)
            p.wait(timeout=5)
            drain(0.1)
            os.close(master)
            assert p.returncode == 0, f"TUI exited {p.returncode}"
            assert b"\x1b[?1049h" in out and b"\x1b[?1049l" in out, "alt screen not restored"
            return {"rendered_bytes": len(out), "exit_code": p.returncode}

        runner.run_test("ui", "tui_real_pty_5k_lines_stress", test_tui_pty_stress_5k_lines)

        def test_gui_live_wayland_launch():
            env = os.environ.copy()
            # Only launch if a display server is present; fail clearly if crashed immediately.
            if not (env.get("WAYLAND_DISPLAY") or env.get("DISPLAY")):
                return {"skipped": "no display server in env"}
            p = subprocess.Popen(
                [
                    gui,
                    str(sim_usb / "fixtures" / "fusion360_30kw_flange.nc"),
                    "-p",
                    "laser_sys1_30kw.toml",
                    "--force-offline",
                ],
                cwd=str(work_tmp),
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                env=env,
            )
            time.sleep(1.5)
            poll_rc = p.poll()
            if poll_rc is not None:
                out, err = p.communicate(timeout=2)
                raise AssertionError(f"lg-gui exited prematurely with rc={poll_rc}: stderr={err}")
            p.terminate()
            out, err = p.communicate(timeout=5)
            assert "panicked at" not in err, f"lg-gui panicked: {err}"
            return {"stayed_alive_1_5s": True, "clean_sigterm": True, "stderr_len": len(err)}

        runner.run_test("ui", "gui_live_wayland_launch_smoke", test_gui_live_wayland_launch)

    finally:
        shutil.rmtree(work_tmp, ignore_errors=True)

    summary = runner.save(RESULTS_PATH)
    print(
        f"\n=== BENCH SUITE SUMMARY: {summary['passed']}/{summary['total']} PASSED, "
        f"{summary['failed']} FAILED ({summary['total_duration_s']}s) ==="
    )
    print(f"Telemetry written to: {RESULTS_PATH}")
    sys.exit(0 if summary["failed"] == 0 else 1)


if __name__ == "__main__":
    main()
