; Intentionally unsafe G-code fixture for verifying laser-guard interlocks
G21
G90
M8
G0 X100.0 Y100.0 Z5.0
; Over-power S8500 exceeds 6kW profile max S6000
M3 S8500
; Excessive feedrate F50000 exceeds 40000 mm/min limit
G1 X500.0 Y500.0 F50000
; Hard travel envelope violation: X1600 > 1524 and Y3200 > 3048
G1 X1600.0 Y3200.0
; Laser-on during rapid move (M5 was never issued before G0)
G0 X200.0 Y200.0
M5
M9
M30
