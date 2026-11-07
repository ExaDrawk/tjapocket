"""Regression: roll body and cap have matching outline coverage at the seam."""
from pathlib import Path
from PIL import Image

sheet=Image.open(Path(__file__).resolve().parents[1]/"app/src/main/assets/skins/pocket-simple/Graphics/5_Game/Notes.png").convert("RGBA")
for first,radius in ((5,35),(8,53)):
    seam=(first+2)*130
    body=[sheet.getpixel((seam-3,y)) for y in range(130)]
    cap=[sheet.getpixel((seam+1,y)) for y in range(130)]
    body_edges=[y for y,c in enumerate(body) if c[3]>=128]
    cap_edges=[y for y,c in enumerate(cap) if c[3]>=128]
    assert body_edges[0]==cap_edges[0] and body_edges[-1]==cap_edges[-1],(radius,body_edges,cap_edges)
    assert all(abs(body[y][3]-cap[y][3])<=40 for y in range(130)),radius
    assert all(sheet.getpixel((seam+radius+2,y))[3]==0 for y in range(130)),radius
print("small and large roll seams are tangent, without extra outer pixels")
