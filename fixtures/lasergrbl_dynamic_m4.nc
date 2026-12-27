; LaserGRBL / LightBurn dynamic power (M4 S0) sample for 6kW hybrid flatbed
G21
G90
M8
M4 S0
G0 X50.0 Y50.0 Z2.0
; Contour 1: 100x100 square with dynamic power active
G1 X150.0 Y50.0 S4200 F6000
X150.0 Y150.0
X50.0 Y150.0
X50.0 Y50.0
; Rapid travel to Contour 2 with S0 (beam off, M4 still armed)
G0 X300.0 Y50.0 S0
; Contour 2: 50x50 square
G1 X350.0 Y50.0 S3800 F5000
X350.0 Y100.0
X300.0 Y100.0
X300.0 Y50.0
G0 X0.0 Y0.0 S0
M5
M9
M30
