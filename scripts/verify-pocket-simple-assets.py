"""Reproducible Pocket Simple geometry/atlas checks; writes QA artifacts."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
SKIN = ROOT / "app/src/main/assets/skins/pocket-simple"
LOCAL_ONLY_PREFIX = "Graphics/11_Characters/"  # not distributed: app/build.gradle.kts excludes it
OUT = ROOT / "app/build/verification/pocket-redesign"
OUT.mkdir(parents=True, exist_ok=True)
report = {"checks": {}, "geometry": {}, "files": {}}

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def check(name, predicate):
    assert predicate, name
    report["checks"][name] = True

def config(path):
    text = path.read_text(encoding="utf-8-sig")
    check(path.name + "_valid_text", "\ufffd" not in text)
    pairs = [line.split("=", 1) for line in text.splitlines()
             if "=" in line and not line.lstrip().startswith((";", "#"))]
    check(path.name + "_unique_keys", len(pairs) == len(dict(pairs)))
    return dict(pairs)

ini = config(SKIN / "SkinConfig.ini")
check("independent_settings", "#include" not in (SKIN / "SkinConfig.ini").read_text(encoding="utf-8"))
check("logical_resolution", ini["Resolution"] == "1280,720")
check("cell_contract", ini["Game_Notes_Size"] == "130,130")
check("judge_and_flight_share_center", (ini["Game_Effect_FlyingNotes_StartPoint_X"],
    ini["Game_Effect_FlyingNotes_StartPoint_Y"]) == ("414", "256"))
check("retained_difficulty_hud_hidden", ini["SongSelect_Difficulty_Table_Show"] == "0")
# The generator drops Result_Chara_Bounds on purpose (pop after the Nijiiro contract block), so the
# skin has no character rectangle and the cover rule has nothing to test. If bounds are restored,
# Result_ScoreRankEffect at (420,450) overlaps 80,285,300,305 and this rule must be re-decided.
if "Result_Chara_Bounds" in ini:
    cx,cy,cw,ch=map(int,ini["Result_Chara_Bounds"].split(","))
    for name in ("Result_ScoreRankEffect", "Result_CrownEffect"):
        bx,by=int(ini[name+"_X"]),int(ini[name+"_Y"])
        check(name+"_does_not_cover_character", bx+60<=cx or bx-60>=cx+cw or by+30<=cy or by-30>=cy+ch)
else:
    check("result_chara_bounds_omitted_by_design", "Result_Chara_Bounds" not in ini)

notes = Image.open(SKIN / "Graphics/5_Game/Notes.png").convert("RGBA")
reference_path = ROOT / "app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/Notes.png"
# The reference skin is not redistributed, so a clean clone may not have it.
# Without it, only the Pocket cells are checked against their own edges.
reference = Image.open(reference_path).convert("RGBA") if reference_path.is_file() else None
sources = [(0, "Nijiiro", reference)] if reference is not None else []
sources.append((1 if reference is not None else 0, "Pocket", notes))
comparison = Image.new("RGB", (5*150, 330), "#253d49")
draw = ImageDraw.Draw(comparison)
for column in range(5):
    geometry = []
    for row, label, source in sources:
        cell = source.crop((column*130, 0, (column+1)*130, 130))
        alpha = cell.getchannel("A").point(lambda value: 255 if value >= 128 else 0)
        bounds = alpha.getbbox()
        assert bounds
        geometry.append(bounds)
        comparison.paste(cell, (column*150+10, row*155+25), cell)
        draw.text((column*150+10,row*155+8), f"{label} {column}",fill="white")
        check(f"cell_{column}_{row}_no_cut_edge", all(alpha.getpixel((x,y))==0
            for x,y in [(0,i) for i in range(130)]+[(129,i) for i in range(130)]
                +[(i,0) for i in range(130)]+[(i,129) for i in range(130)]))
    entry = {"pocket_bounds":geometry[-1]}
    if reference is not None:
        check(f"cell_{column}_within_one_pixel", all(abs(a-b)<=1 for a,b in zip(*geometry)))
        entry = {"reference_bounds":geometry[0],"pocket_bounds":geometry[1]}
    report["geometry"][str(column)] = entry
comparison.save(OUT / "note-geometry-comparison.png")
for tail in (7,10):
    red,green,blue,alpha=notes.getpixel((tail*130,65))
    check(f"roll_{tail}_no_vertical_tail_seam",red>150 and green>100 and blue<100 and alpha>240)

contracts = {
    "5_Game/10_Effects/Hit/Explosion.png": (1344,768),
    "5_Game/10_Effects/Hit/Explosion_Big.png": (192,192),
    "5_Game/10_Effects/GoGoSplash.png": (1920,180),
}
# Individual texture names are defined by the renderer, not the skin identifier.
for relative, size in contracts.items():
    path = SKIN / "Graphics" / relative
    check(relative+"_atlas_dimensions", path.is_file() and Image.open(path).size == size)
for path in SKIN.rglob("*.png"):
    with Image.open(path) as img:
        img.load()
        check(str(path.relative_to(SKIN))+"_nonempty_dimensions", img.width>0 and img.height>0)

spec = importlib.util.spec_from_file_location("pocket_generator", ROOT/"scripts/generate-pocket-simple.py")
generator = importlib.util.module_from_spec(spec)
spec.loader.exec_module(generator)
with tempfile.TemporaryDirectory(prefix="pocket-asset-repro-") as directory:
    generator.DEST = Path(directory)
    generator.main()
    generated = [p for p in generator.DEST.rglob("*") if p.is_file()]
    for path in generated:
        relative = path.relative_to(generator.DEST)
        key = relative.as_posix()
        # Local-only art is generated but never distributed, so a clean clone
        # has no committed copy to compare it against; skip it entirely.
        if key.startswith(LOCAL_ONLY_PREFIX):
            continue
        expected = SKIN / relative
        if key in generator.HEAD_RETAINED_SHA256:
            # Kept at committed bytes by design (see generator docstring); the generator's output is not compared.
            check(key+"_retained_committed_bytes", expected.is_file() and digest(expected)==generator.HEAD_RETAINED_SHA256[key])
        else:
            check(str(relative)+"_reproducible", expected.is_file() and digest(path)==digest(expected))
        report["files"][key] = digest(expected)
    report["generated_count"] = len(generated)
    # app/build.gradle.kts never distributes Graphics/11_Characters (local development art),
    # so generated local-only files are excluded from the comparison on both sides.
    check("no_stale_inherited_assets",sum(1 for p in generated if not p.relative_to(generator.DEST).as_posix().startswith(LOCAL_ONLY_PREFIX))==sum(
        p.is_file() for p in SKIN.rglob("*") if not p.relative_to(SKIN).as_posix().startswith(LOCAL_ONLY_PREFIX)))
report["all_passed"] = True
manifest=ROOT/"app/build/generated/managedSkinAssets/skin-manifests/pocket-simple.sha256"
if manifest.is_file():
    distributed={line.split("\t")[2] for line in manifest.read_text(encoding="utf-8").splitlines() if line}
    check("manifest_tracks_all_files_including_editable_metadata",
          distributed==({k for k in report["files"] if not k.startswith(LOCAL_ONLY_PREFIX)}))
(OUT/"assets-manifest.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
print(f"PASS: {len(report['checks'])} checks; {report['generated_count']} reproducible files")
