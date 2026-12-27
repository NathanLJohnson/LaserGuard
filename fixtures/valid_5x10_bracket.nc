; Valid 5x10 ft sheet steel bracket program for 6kW hybrid fiber laser
; Fits cleanly within X[0..1524] Y[0..3048] Z[0..200] mm, S <= 6000, F <= 40000
G21
G90
G28
M8
G0 Z15.0
; Pierce #1: internal mounting hole (20mm radius circle centered at X200 Y300)
G0 X220.0 Y300.0
G0 Z2.0
M3 S4200
G2 X220.0 Y300.0 I-20.0 J0.0 F4800
M5
G0 Z15.0
; Pierce #2: outer bracket perimeter (400mm x 600mm)
G0 X100.0 Y100.0
G0 Z2.0
M3 S5500
G1 X500.0 Y100.0 F6500
G1 X500.0 Y700.0
G1 X100.0 Y700.0
G1 X100.0 Y100.0
M5
G0 Z50.0
G0 X0.0 Y0.0
M9
M30
