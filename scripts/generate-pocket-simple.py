"""Generate Pocket Simple's original flat artwork; never edits reference skins.

Requires Pillow 13.0.0 (the version that produced the committed bytes; other
versions rasterise text and rounded corners differently). Geometry follows the
existing 720p renderer contract. All pixels are drawn here; the bundled OFL font
supplies Japanese glyphs.

Under Pillow 13.0.0 these files do not reproduce the committed bytes of the
non-dan art, so they are kept at their git HEAD bytes and must not be regenerated
without a reason:
  Graphics/3_SongSelect/ScoreRank.png,
  Graphics/3_SongSelect/Song_Panel/Song_Panel_Song.png,
  Graphics/5_Game/FuseRoll.png, Graphics/5_Game/Judge.png,
  Graphics/5_Game/SENotes.png
Copy them back from git HEAD after running this script (`git show HEAD:<path>`),
or the release diff picks up unrelated rasterisation changes.
"""
from pathlib import Path
import math
import colorsys
import shutil
import runpy
from PIL import Image, ImageDraw, ImageFont
import os as _os
import sys as _sys
_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))  # python -I ignores the script's folder
from pocket_simple_design_art import (
    DAN_LINE, DAN_WASH, INK, PAPER, paint_exam_cymbol, paint_exam_range,
    paint_failed, paint_nameplate, paint_ordinal, paint_result_number,
    paint_small_exam_cymbol, paint_song_panel_main,
)

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "app/src/main/assets/skins/pocket-simple"
REFERENCE = ROOT / "app/src/main/assets/skins/jpn-nijiiro"
# Files the docstring keeps at their git HEAD bytes: this generator does not reproduce
# them under the pinned Pillow (13.0.0 here as well). The values are the committed
# SHA-256s, so verify-pocket-simple-assets.py checks them without regenerating.
HEAD_RETAINED_SHA256 = {
    "Graphics/3_SongSelect/ScoreRank.png": "e4e006e5a0e7de4df4cdefb4de253be6c0604b882d5ba8552d002201ecc21dab",
    "Graphics/3_SongSelect/Song_Panel/Song_Panel_Song.png": "626f91afe081d04bcdf4cc3cbf58d48dba8925da68f7fae2a06060281867ef7f",
    "Graphics/5_Game/FuseRoll.png": "375086646e82aa61a9d6cd49fe139581f4a2bfb54d00f8dc984c740dd56539cf",
    "Graphics/5_Game/Judge.png": "6811114f9d348081e09f749993acc270535a122c07c13f697481459411b716ec",
    "Graphics/5_Game/SENotes.png": "e8e7dc505e34b1fd2c32fb57cd6dbce69324ad57662de66ee28b6941e0415edf",
}
RED = "#e94e40"
BLUE = "#2396bd"
COURSES = (("かんたん", "#dc6949"), ("ふつう", "#6c9d4c"),
           ("むずかしい", "#398caf"), ("おに", "#ad508e"), ("裏", "#8460aa"))
FONT = REFERENCE / "Fonts/NotoSansJP-Medium.ttf"
if not FONT.exists():
    FONT = DEST / "Fonts" / "NotoSansJP-Medium.ttf"
GOLD = "#e6b83d"
CANVAS = (1280, 720)
JUDGE_METER_CONFIG = dict(Game_Judge_Meter="8,418",Game_Judge_Meter_Perfect="115,493",
    Game_Judge_Meter_Good="115,545",Game_Judge_Meter_Miss="115,597",Game_Judge_Meter_Roll="115,649",
    Game_Judge_Meter_HitRate="197,430",Game_Judge_Meter_PerfectRate="197,493",
    Game_Judge_Meter_GoodRate="197,545",Game_Judge_Meter_MissRate="197,597")
# 段位の配置はアーケード版2026の画面を実測し、1280×720に換算。
# 座標は文字の見た目ではなく、Pocketの各描画アンカーに渡す値。
DAN_CONFIG = dict(line.split("=", 1) for line in """
Game_DanC_X=824,84,84,84
Game_DanC_Y=92,281,281,281
Game_DanC_Size=964,94
Game_DanC_Number_Size=48,58
Game_DanC_Small_Number_Size=24,29
Game_DanC_MiniNumber_Size=18,20
Game_DanC_ExamType_Size=247,35
Game_DanC_ExamRange_Size=54,30
Game_DanC_ExamFont_Size=14
Game_DanC_Offset=254,31
Game_DanC_Number_Small_Number_Offset=282,46
Game_DanC_Exam_Offset=235,23
Game_DanC_Padding=12
Game_DanC_Number_Padding=35
Game_DanC_Base_Offset_X=0,482
Game_DanC_Base_Offset_Y=0,0
Game_DanC_SmallBase_Offset_X=744,404
Game_DanC_SmallBase_Offset_Y=124,124
Game_DanC_DanIcon_Offset=26,56
Game_DanC_DanIcon_Offset_Mini=-16,11
Game_DanC_Dan_Plate=1680,803
Game_DanC_Title_X=806,806
Game_DanC_Title_Y=257,237
Game_DanC_SubTitle=806,277
Game_DanC_Title_Size=30
Game_DanC_SubTitle_Size=22
Game_DanC_Title_MaxWidth=710
Game_DanC_SubTitle_MaxWidth=710
DaniSelect_DanSides_X=241,1199
DaniSelect_DanSides_Y=143,143
DaniSelect_DanPlate=184,308
DaniSelect_Rank=173,422
DaniSelect_Bloc2=291,412
DaniSelect_Text_Gauge=398,429
DaniSelect_Value_Gauge=370,470
DaniSelect_DanIcon_X=314,314,314
DaniSelect_DanIcon_Y=195,269,343
DaniSelect_Title_X=421,421,421
DaniSelect_Title_Y=171,244,317
DaniSelect_Difficulty_Cymbol_X=378,378,378
DaniSelect_Difficulty_Cymbol_Y=180,253,326
DaniSelect_Level_Number_X=380,380,380
DaniSelect_Level_Number_Y=207,280,353
DaniSelect_Level_Number_Interval=10,0
DaniSelect_Soul_Number_Interval=16,0
DaniSelect_Soul_Number_Text_Width=80
DaniSelect_Exam_Number_Interval=16,0
DaniSelect_Exam_Number_Text_Width=48
DaniSelect_Font_DanSong_Size=24
DaniSelect_Font_Exam_Size=19
DaniSelect_Exam_Bloc_X=515,515,515
DaniSelect_Exam_Bloc_Y=412,500,587
DaniSelect_Exam_X=590,590,590
DaniSelect_Exam_Y=465,553,641
DaniSelect_Exam_X_Ex=536,536,536
DaniSelect_Exam_Y_Ex=465,553,641
DaniSelect_Exam_Interval=217,0
DaniSelect_Exam_Title_X=615,615,615
DaniSelect_Exam_Title_Y=429,517,605
DaniSelect_Challenge_Select_X=381,476,701
DaniSelect_Challenge_Select_Y=355,358,358
DaniSelect_Challenge_Select_Rect_Option=381,355,65,64
DaniSelect_Challenge_Select_Rect_Start=476,358,196,58
DaniSelect_Challenge_Select_Rect_Back=701,358,197,58
DaniSelect_Plate=760,19
DaniSelect_Plate_Move=45,0
DaniSelect_Plate_Center_Move=0,13
DaniSelect_Plate_Title_Offset=0,51
DaniSelect_DanPlateTitle_Size=56
DaniSelect_DanPlateTitle_Offset=0,-75
DaniSelect_DanIconTitle_Size=24
DaniSelect_DanIconTitle_Offset=0,0
DaniSelect_DanIcon_Color=#277790,#497851,#9d4e63,#ff00ff,#ffff00,#00ffff,#a52a2a,#808080,#006400,#000000
DanResult_StatePanel=0,0
DanResult_SongPanel_Main_X=256,256,256
DanResult_SongPanel_Main_Y=102,286,470
DanResult_Difficulty_Cymbol_X=377,377,377
DanResult_Difficulty_Cymbol_Y=146,330,514
DanResult_Level_Number_X=386,386,386
DanResult_Level_Number_Y=155,339,523
DanResult_Sections_Perfect_X=460,460,460
DanResult_Sections_Perfect_Y=202,386,570
DanResult_Sections_Good_X=670,670,670
DanResult_Sections_Good_Y=202,386,570
DanResult_Sections_Miss_X=882,882,882
DanResult_Sections_Miss_Y=202,386,570
DanResult_Sections_Roll_X=1094,1094,1094
DanResult_Sections_Roll_Y=202,386,570
DanResult_Perfect=751,97
DanResult_Good=751,139
DanResult_Miss=751,180
DanResult_Roll=1055,97
DanResult_MaxCombo=1055,139
DanResult_TotalHit=1055,180
DanResult_Score=564,141
DanResult_Exam=232,254
Game_DanC_Exam_Number_Scale=0.40
DanResult_DanTitles_X=421,421,421
DanResult_DanTitles_Y=139,323,507
DanResult_DanIcon_X=312,312,312
DanResult_DanIcon_Y=156,340,524
DanResult_Rank=184,362
DanResult_Font_DanTitles_Size=24
""".strip().splitlines())
NOTE_CELL = 130
JUDGE_CENTER = (414, 256)
JUDGE_ORIGIN = tuple(v-NOTE_CELL//2 for v in JUDGE_CENTER)
LANE_SUB_Y = JUDGE_ORIGIN[1] + NOTE_CELL
LANE_SUB_HEIGHT = 28
SENOTE_SIZE = (136,30)
SELECT_LIST = (536, 128, 704, 504)
SELECT_DETAIL = (40, 128, 464, 310)
SELECT_ROWS = 7
SELECT_ROW_HEIGHT = 64
GAME_GAUGE = (700,44)
RESULT_GAUGE = (487,35)
GAUGE_STEPS = 50
RAINBOW_FRAMES = 24


class SmoothDraw:
    """Author in logical pixels before alpha-safe supersampling."""
    def __init__(self, draw, factor=2): self.draw, self.factor = draw, factor
    def __getattr__(self, name):
        def paint(xy, *args, **kwargs):
            def scale(v): return tuple(scale(n) for n in v) if isinstance(v, (tuple, list)) else v*self.factor
            for key in ("width", "radius", "stroke_width"):
                if key in kwargs: kwargs[key] = round(kwargs[key]*self.factor)
            if "font" in kwargs: kwargs["font"] = ImageFont.truetype(str(FONT), kwargs["font"].size*self.factor)
            if name == "rounded_rectangle" and args: args = (args[0]*self.factor, *args[1:])
            return getattr(self.draw, name)(scale(xy), *args, **kwargs)
        return paint


def image(path, size, paint, color=(0, 0, 0, 0), supersample=2, resample=Image.Resampling.LANCZOS):
    result = Image.new("RGBA", (size[0]*supersample,size[1]*supersample), color)
    paint(SmoothDraw(ImageDraw.Draw(result),supersample), size)
    result = result.convert("RGBa").resize(size,resample).convert("RGBA")
    target = DEST / path if path.startswith("Modules/") else DEST / "Graphics" / path
    target.parent.mkdir(parents=True, exist_ok=True)
    # HEAD_RETAINED files are not reproducible under this Pillow build; never
    # overwrite committed bytes when regenerating the real skin.
    retained_key = path if path.startswith("Modules/") else "Graphics/" + path
    if retained_key in HEAD_RETAINED_SHA256 and target.is_file():
        return
    result.save(target, optimize=True)


def badge_image(path, size, paint):
    # Area coverage avoids ringing outside tiny transparent badge edges.
    image(path,size,paint,supersample=8,resample=Image.Resampling.BOX)
    if "Graphics/" + path in HEAD_RETAINED_SHA256 and (DEST / "Graphics" / path).is_file():
        return
    target = DEST / "Graphics" / path
    with Image.open(target) as badge:
        badge.resize(tuple(round(v*1.3) for v in size), Image.Resampling.LANCZOS).save(target)


def senote_artwork():
    # Same row contract as OpenTaiko; all glyph artwork is generated locally.
    rows = ("ドン", "ド", "コ", "カッ", "カ", "ドン", "カッ", "連打", "", "", "連打", "ふうせん")
    for name, words in (("SENotes.png", rows),
                        ("SENotes_Extension.png", ("ドンカッ", "ばくだん", "連打", "くすだま"))):
        def paint(draw,size,words=words):
            font=ImageFont.truetype(str(FONT),20)
            for i,word in enumerate(words):
                if not word: continue
                left,top,right,bottom=font.getbbox(word,anchor="mm")
                label(draw,(68-(left+right)/2,i*30+15-(top+bottom)/2),word,20)
        image("5_Game/"+name,(136,30*len(words)),paint)


def label(draw, at, text, size=26, fill=INK, stroke=0):
    draw.text(at, text, font=ImageFont.truetype(str(FONT), size), fill=fill, anchor="mm",
              stroke_width=stroke, stroke_fill=INK)


def label_left(draw, at, text, size=26, fill=INK):
    draw.text(at, text, font=ImageFont.truetype(str(FONT), size), fill=fill, anchor="lt")


# 段位素材のファイル名・セル順は描画側の契約。絵柄は Pocket の自作。
DAN_LEVEL = ("#ae513f", "#486f5b", "#2c6685", "#854b70", "#795921", "#9d413f")
DAN_GRADE = ("#4b6475", "#795745", "#385c72", "#24637b", "#694f73", "#725420")
DAN_DIFFICULTY = ("#99452f", "#356848", "#265c82", "#8b395e", "#61457d")
DAN_SNOW = "#f6fafc"
DAN_GAUGE_WIDTH, DAN_GAUGE_HEIGHT = 645, 54
# 0.5.3 の条件名は白字＋茶縁（Dan_Cert.cs:135, CActSelect段位リスト.cs:68: TitleTextureKey(White, SaddleBrown)）。
# 字の色は固定なので、その下の帯を Nijiiro の条件名帯と同じ明るい茶系の pill にする（参照: #f5dbae / #98735e）。
DAN_CREAM = "#f5dbae"
DAN_BROWN = "#98735e"
# 未達の 0 は 0.5.3 の灰色（0x808080 乗算）で出る。灰色の数字が読める暗さにする。
DAN_TRACK = "#4b7082"


def mix(color, other, amount):
    a = [int(color[i:i + 2], 16) for i in (1, 3, 5)]
    b = [int(other[i:i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join(f"{round(x + (y - x) * amount):02x}" for x, y in zip(a, b))


def dan_geometry(key):
    return tuple(map(int, DAN_CONFIG[key].split(",")))


def label_pill(draw, cx, top, height, half=70, radius=10):
    # 幅 140px は、19pt でいちばん長い条件名「叩けた爆弾」125px に左右 7.5px の余白を足したもの。
    # 条件名の帯。字は中心 cx、上端 top から height の中に入る（縁は茶色の 2px）。
    draw.rounded_rectangle((cx - half, top, cx + half, top + height - 1), radius=radius,
                           fill=DAN_CREAM, outline=DAN_BROWN, width=2)


def dan_select_badge():
    def paint(draw, size):
        w, h = size
        draw.rectangle((1, 1, w - 2, h - 2), fill=DAN_WASH, outline=DAN_LINE, width=1)
        label(draw, (55, 15), "段位認定", 15, INK)
    image("3_SongSelect/Dan_Badge.png", (110, 30), paint)


def dan_select_artwork():
    image("3_DaniSelect/Background.png", CANVAS, lambda draw, size: None, PAPER)
    def board(draw, size):
        draw.rectangle((235, 137, 1232, 688), fill="white", outline=DAN_LINE, width=1)
        # 曲名は 0.5.3 の TitleTextureKey が白字＋黒縁で固定（CActSelect段位リスト.cs:535）。
        # 白い板の上では黒縁だけが字を作って汚いので、曲名の背後だけ濃色の帯にする。
        title_y = dan_geometry("DaniSelect_Title_Y")
        # 字（白＋黒縁）は y+12〜y+40 に入る。黒縁は濃色の帯に溶けて、白字だけが読める。
        for y in title_y:
            draw.rounded_rectangle((400, y + 4, 1180, y + 46), radius=12, fill=INK)
        # 曲順は行の先頭で読み、色は番号にだけ使う。細い罫線が行の境界。
        for index, cy in enumerate(dan_geometry("DaniSelect_DanIcon_Y")):
            paint_ordinal(draw, label, index, (314, cy), (22, 22), 2, (22, 19, 22)[index])
            draw.line((280, cy + 35, 1188, cy + 35), fill=DAN_LINE, width=1)
        draw.rectangle((280, 380, 1188, 402), fill=DAN_WASH)
        label(draw, (416, 389), "合格条件", 22)
    image("3_DaniSelect/Bar_Center.png", CANVAS, board)
    def plate(draw, size):
        cell = size[0] // 7
        for index, color in enumerate(DAN_LEVEL):
            x = index * cell
            draw.rectangle((x + 1, 1, x + cell - 2, size[1] - 2),
                           fill=mix(color, "#ffffff", 0.84), outline=mix(color, "#ffffff", 0.30), width=1)
        # 点滅用セルは輪郭だけ。段位の黒文字の上に重ねても読める。
        draw.rectangle((6 * cell + 1, 1, size[0] - 2, size[1] - 2), outline=INK, width=2)
    # 0.5.3 の参照スキンと同じ 392x119（1 セル 56x119）。縦2文字の段位名が収まる高さ。
    # 縦2文字の段位名（engine は上端 y+36、文字間 ink+10 で送る）の下に 10px 以上の余白をとる。
    image("3_DaniSelect/Plate.png", (392, 126), plate)
    def plates(draw, size):
        for index, color in enumerate(DAN_GRADE):
            x = index * 160
            draw.rectangle((x + 2, 2, x + 157, 328), fill=color, outline="white", width=2)
    image("3_DaniSelect/DanPlates.png", (960, 331), plates)
    # 0.5.3 の6セルは残し、装飾だけだった両側の帯を描かない。
    image("3_DaniSelect/DanSides.png", (168, 538), lambda draw, size: None)

    def order_icon(draw, size):
        # Rust が曲順の色を乗算するので、素材は無地にする。
        # 本家 img_04: the 1st badge is 30px of 750 (≈51px at 1280), its centre on the row's left edge.
        draw.ellipse((1, 1, 49, 49), fill="#b6b6b6")
        draw.ellipse((3, 3, 47, 47), fill="white")
    image("3_DaniSelect/DanIcon.png", (51, 51), order_icon)

    def block(slots, label_x):
        def paint(draw, size):
            w, h = size
            draw.rectangle((1, 1, w - 2, h - 2), fill=DAN_SNOW)
            draw.line((1, h - 2, w - 2, h - 2), fill=DAN_LINE, width=1)
            for index in range(1, slots):
                x = dan_geometry("DaniSelect_Exam_Interval")[0] * index
                draw.line((x, 7, x, h - 9), fill=DAN_LINE, width=1)
            # 条件名（白字＋茶縁）の帯。engine は左上 y-12 に、中心 x で描く（select.rs:3941-3942）。
            # 字の実際のインクは em 箱より下に寄る（実測で中心 top+23）。帯の中心も同じ高さに置く。
            # 実測: 字のインクは 424..449（中心 436.5）。下は値の「以上」のインクが 454 から始まるので、
            # 上下 4px が最大の対称な余白。帯 420..453。
            label_pill(draw, label_x, 8, 34)
        return paint
    # label_x は各 Bloc の左端からの条件名の中心 x（Exam_Title_X 615 - Bloc 515、Text_Gauge 398 - Bloc2 291）。
    image("3_DaniSelect/Bloc0.png", (662, 84), block(1, 100))
    image("3_DaniSelect/Bloc1.png", (662, 84), block(3, 100))
    image("3_DaniSelect/Bloc2.png", (213, 112), block(1, 107))
    def difficulty(draw, size):
        for index, (word, color) in enumerate(zip(("易", "普", "難", "鬼", "裏"), DAN_DIFFICULTY)):
            cx = index * 53 + 26.5
            draw.rectangle((cx - 17, 10, cx + 17, 42), fill=mix(color, "#ffffff", 0.83),
                           outline=color, width=1)
            label(draw, (cx, 25), word, 20, color)
    image("3_DaniSelect/Difficulty_Cymbol.png", (265, 53), difficulty)
    image("3_DaniSelect/Level_Number.png", (140, 18),
          lambda draw, size: [label(draw, (index * 14 + 7, 9), str(index), 15, INK) for index in range(10)])
    def exam_numbers(draw, size):
        # 数字と以上/未満は同じ 24pt・同じ縁（0.5px）。ラベル幅は DaniSelect_Exam_Number_Text_Width=48。
        for index in range(10):
            label(draw, (index * 20 + 10, 12), str(index), 24, INK, 0.5)
        label(draw, (24, 34.5), "以上", 24, INK, 0.5)
        label(draw, (72, 34.5), "未満", 24, INK, 0.5)
    image("3_DaniSelect/ExamNumber.png", (200, 48), exam_numbers)
    def soul_numbers(draw, size):
        for index in range(10):
            label(draw, (index * 23 + 11.5, 15), str(index), 26, INK, 0.5)
        # 0.5.3 tSoulDraw (CActSelect段位リスト.cs:592-607) puts the unit at
        # x + 16*桁数 and the digits' 23px cells end at x + 7*桁数 + 18, so a
        # 1-digit value has 9px less room. Start the unit 19px into its 80px
        # cell (20pt = 60px wide, 19..79) to clear 1, 2 and 3 digits.
        label(draw, (49, 45), "%以上", 20, INK, 0.5)
    image("3_DaniSelect/SoulNumber.png", (230, 60), soul_numbers)
    # クリック領域・表示領域は同じ矩形から作る。
    buttons = [(dan_geometry(f"DaniSelect_Challenge_Select_Rect_{key}"), text)
               for key, text in (("Option", "設定"), ("Start", "挑戦する"), ("Back", "挑戦しない"))]
    def base(draw, size):
        draw.rectangle((0, 0, 1279, 719), fill=(25, 53, 68, 165))
        draw.rectangle((200, 214, 1080, 433), fill="white", outline=INK, width=2)
        draw.line((201, 340, 1079, 340), fill=DAN_LINE, width=1)
        # The question is the 0.7 locale string (Locales/ja/dan_select.json, DANSELECT_CONFIRM); 0.5.3 has no such text.
        label(draw, (640, 307), "挑戦しますか？", 34, INK)
    image("3_DaniSelect/Challenge_Select_0.png", CANVAS, base)
    def highlights(draw, size):
        for (x, y, w, h), _ in buttons:
            draw.rectangle((x, y, x + w - 1, y + h - 1), fill="#bbdce9", outline="#34748b", width=3)
    image("3_DaniSelect/Challenge_Select_2.png", CANVAS, highlights)
    def frame(draw, size):
        for (x, y, w, h), text in buttons:
            draw.rectangle((x, y, x + w - 1, y + h - 1), outline="#34748b", width=2)
            label(draw, (x + w / 2, y + h / 2), text, 22, INK)
    image("3_DaniSelect/Challenge_Select_1.png", CANVAS, frame)


def dan_gameplay_artwork():
    image("5_Game/17_DanC/Background.png", CANVAS, lambda draw, size: None)
    rail_x, rail_bottom_gap = dan_geometry("Game_DanC_Offset")
    row_w, row_h = dan_geometry("Game_DanC_Size")
    row_bottom = row_h + int(DAN_CONFIG["Game_DanC_Padding"])
    rail_y = row_bottom - rail_bottom_gap - DAN_GAUGE_HEIGHT

    def track(draw, left, y, width, height):
        draw.rectangle((left - 2, y - 2, left + width + 1, y + height + 1),
                       fill=DAN_TRACK, outline=INK, width=1)

    def base(width, tracks):
        def paint(draw, size):
            for index, scale in enumerate(tracks):
                top = index * row_h
                draw.rectangle((1, top + 1, width - 2, top + row_h - 1),
                               fill="white", outline=DAN_LINE, width=1)
                track(draw, rail_x, top + rail_y, round(DAN_GAUGE_WIDTH * scale), DAN_GAUGE_HEIGHT)
        return paint
    image("5_Game/17_DanC/Base.png", (row_w, row_h * 2), base(row_w, (1, 0.663333333)))
    image("5_Game/17_DanC/Base_Small.png", (row_w // 2, row_h * 2), base(row_w // 2, (0.32154, 0.663333333 * 0.215)))
    image("5_Game/17_DanC/SmallBase.png", (159, 23),
          lambda draw, size: track(draw, 3, 2, 154, 19))

    size = (DAN_GAUGE_WIDTH, DAN_GAUGE_HEIGHT)
    def gauge(path, color):
        image(f"5_Game/17_DanC/{path}.png", size, lambda draw, size: None, color)
    for name, color in (("Normal", "#f2c94c"), ("Reach", "#f8e28a"), ("Clear", "#e58b9c"),
                        ("Low", "#e7a3b0"), ("Flush", "#fff2ce")):
        gauge(f"Gauge_{name}", color)
    def gauge_plate(draw, size):
        draw.rectangle((1, 1, 389, 40), fill="white", outline=DAN_LINE, width=1)
        draw.rectangle((12, 2, 187, 25), fill=INK)
        # The value (bottom at origin+41) and %以上 share a baseline: centre
        # the 22pt label at 26, not 14.
        label(draw, (331, 26), "%以上", 22, INK)
    image("5_Game/17_DanC/Gauge_Base.png", (391, 42), gauge_plate)
    image("5_Game/17_DanC/Failed.png", size, lambda draw, size: paint_failed(draw, size, label))
    def rainbow_fill(phase):
        def paint(draw, size):
            w, h = size
            for x in range(w):
                # 彩度 0.62 は Nijiiro の虹バー（実測 0.62）に合わせた値。
                r, g, b = colorsys.hsv_to_rgb((x / w + phase) % 1.0, 0.62, 0.95)
                # SmoothDraw は座標を 2 倍にするが線幅は変えないので、1px の縦線では
                # 偶数列しか塗られず、縮小後に alpha が半分（約 127）になる。
                # 1 論理 px = 2 列の矩形にして不透明（alpha 255）で描く。
                draw.rectangle((x, 0, x + 0.5, h), fill=(round(r * 255), round(g * 255), round(b * 255), 255))
        return paint
    for frame in range(21):
        # Nijiiro の虹バー。黄色＋濃縁の数字がどの色の上でも読める。
        image(f"5_Game/17_DanC/Rainbow/{frame}.png", size, rainbow_fill(frame / 21))
    def digits(cell, font, colors, stroke=0, y_shift=0):
        def paint(draw, size):
            for row, color in enumerate(colors):
                for index in range(10):
                    label(draw, (index * cell[0] + cell[0] / 2, row * cell[1] + cell[1] / 2 + y_shift),
                          str(index), font, color, stroke)
        return paint
    for art, suffix, font, colors, stroke, shift in (
        ("Number", "Number", 52, ("#ffd24a", "#ffd24a"), 3.0, 1),
        # 以上/未満 (24pt) と同じ字面の下端にそろえる。26pt で上へ 8px ずらすと
        # 29px のセルから字の上端がはみ出し、同じ行のベースラインも合わなかった。
        ("Small_Number", "Small_Number", 24, (INK,), 0.5, 1),
        # 送りは 14px 固定（Dan_Cert.cs:1041-1056）なので、セル幅 18 に 21pt＋縁 2px で
        # 字の実幅を 14〜15px にし、隣の桁と接して 2 桁が 1 つの数に見えるようにする
        # （Nijiiro は 23px セルに実幅 15〜16px）。高さ 20 はミニバーの枠の上に出ない。
        ("MiniNumber", "MiniNumber", 21, ("white", "white"), 2.0, -1),
    ):
        w, h = dan_geometry(f"Game_DanC_{suffix}_Size")
        image(f"5_Game/17_DanC/{art}.png", (w * 10, h * len(colors)), digits((w, h), font, colors, stroke, shift))
    # 描画関数はテクスチャ幅も見出し X の計算に使う。見出しの背面は
    # 0.5.3 が ExamType を下基準で引く位置（Dan_Cert.cs:920-923）に合わせ、
    # Base ではなくこのテクスチャへ焼く。
    type_w, type_h = dan_geometry("Game_DanC_ExamType_Size")
    def exam_type(draw, size):
        # 条件名の帯。字（白＋茶縁）は帯の中に入る。実測: インクは 394..412、帯の下端は 421。
        # 高さ 35 で帯を 387..421 に置き、上下 7/9px の余白を作る。
        for row in range(8):
            top = row * type_h
            draw.rounded_rectangle((0, top, type_w - 1, top + 33), radius=9,
                                   fill=DAN_CREAM, outline=DAN_BROWN, width=2)
    image("5_Game/17_DanC/ExamType.png", (type_w + 12, type_h * 8), exam_type)
    range_w, range_h = dan_geometry("Game_DanC_ExamRange_Size")
    image("5_Game/17_DanC/ExamRange.png", (range_w, range_h * 2), lambda draw, size: paint_exam_range(draw, size, label))
    image("5_Game/17_DanC/ExamCymbol.png", (197, 123), lambda draw, size: paint_exam_cymbol(draw, size, label))
    image("5_Game/17_DanC/Small_ExamCymbol.png", (30, 56), lambda draw, size: paint_small_exam_cymbol(draw, size, label))
    def screen(draw, size):
        draw.rectangle((0, 0, 947, 129), fill=INK)
        draw.rectangle((0, 0, 947, 6), fill=BLUE)
        draw.rectangle((0, 123, 947, 129), fill=BLUE)
        # 左右の幕は別々に描かれる。中央の継ぎ目線は描かない。
    image("5_Game/17_DanC/Screen.png", (948, 130), screen)


def dan_result_artwork():
    seal_rx, seal_ry = 90, 75
    image("7_DanResult/Background.png", CANVAS, lambda draw, size: None, PAPER)

    def summary_base(draw, size):
        # 本家と異なり条件は別ページ。空の条件領域は描かない。
        # 上の線は曲名の字面（下端 86 前後）より下に置き、曲名と重ねない。
        draw.rectangle((234, 90, 1232, 234), fill="white", outline=DAN_LINE, width=1)
        draw.rectangle((312, 98, 595, 185), fill=DAN_WASH)
        for left, right in ((607, 852), (863, 1154)):
            for y in (139, 181):
                draw.line((left + 11, y, right - 11, y), fill=DAN_LINE, width=1)
    image("7_DanResult/StatePanel_Base.png", CANVAS, summary_base)
    def state_labels(draw, size):
        label(draw, (453.5, 108), "スコア", 18)
        for x, y, word in ((616, 106, "良"), (616, 148, "可"), (616, 189, "不可"),
                           (873, 106, "連打数"), (873, 148, "最大コンボ"), (873, 189, "叩いた数")):
            label_left(draw, (x, y), word, 22)
    image("7_DanResult/StatePanel_Main.png", CANVAS, state_labels)
    song_panel_size = (960, 492)
    image("7_DanResult/SongPanel_Base.png", CANVAS, lambda draw, size: None)
    image("7_DanResult/SongPanel_Main.png", song_panel_size, lambda draw, size: paint_song_panel_main(draw, size, label))
    def state_rows(draw, size):
        w, h = size[0], size[1] // 2
        # 曲行と X/Y を共有する。縦位置を独立させるキーはない。
        for row, columns in enumerate((1, 3)):
            top = row * h
            draw.rectangle((13, top + 1, w - 17, top + h - 2), fill="white", outline=DAN_LINE, width=1)
            draw.rectangle((14, top + 2, w - 18, top + 27), fill=DAN_WASH)
            for column in range(1, columns):
                x = column * (w // columns)
                draw.line((x, top + 38, x, top + h - 8), fill=DAN_LINE, width=1)
    image("7_DanResult/State_Panel.png", (song_panel_size[0], 188), state_rows)
    image("7_DanResult/Exam_Number.png", (200, 24),
          lambda draw, size: [label(draw, (index * 20 + 10, 12), str(index), 18, INK, 0.5) for index in range(10)])
    def exam_range(draw, size):
        for row, word in enumerate(("以上", "未満")):
            top = row * 27
            draw.rectangle((1, top + 1, 45, top + 25), fill=INK)
            label(draw, (23, top + 13), word, 18, "white", 0.5)
    image("7_DanResult/Exam_Range.png", (47, 54), exam_range)
    image("7_DanResult/Number.png", (280, 39),
          lambda draw, size: [label(draw, (index * 28 + 14, 19.5), str(index), 30, INK) for index in range(10)])
    def percent(draw, size):
        label(draw, (30, 30), "%", 46, INK)
        label(draw, (90, 30), "%", 46, GOLD)
    image("7_DanResult/Percent.png", (120, 60), percent)
    # Cell order is Rust's dan_rank_cell: index = pass + combo * 2, where pass 0 =
    # 合格 and 1 = 金合格, combo 0 = normal, 1 = full combo, 2 = all perfect.
    # The ring colour follows the combo; 金合格 uses the gold variant of it.
    # 7 cells as in C# (CStage結果.cs:1157-1176): cell 0 is the failure stamp, which Rust reads as
    # the 7-column sheet's cell 0 (dan_rank_cell), so the failure needs no text overlay.
    stamps = (("#486875", "不合格"), ("#277790", "合格"), ("#8e6521", "金合格"),
              ("#497851", "合格"), ("#927034", "金合格"),
              ("#806083", "合格"), ("#a77629", "金合格"))
    def ranks(draw, size):
        cell = size[1]
        for index, (color, word) in enumerate(stamps):
            cx, cy = (index + 0.5) * cell, cell / 2
            draw.ellipse((cx - seal_rx, cy - seal_ry, cx + seal_rx, cy + seal_ry),
                         fill=mix(color, "#ffffff", 0.90), outline=color, width=3)
            label(draw, (cx, cy - 2), word, 44 if len(word) == 3 else 54, color)
    image("7_DanResult/Rank.png", (2338, 334), ranks)
    def effect(draw, size):
        w, h = size
        draw.ellipse((50, 50, w - 50, h - 50), outline=(230, 184, 61, 160), width=8)
    image("7_DanResult/Rank_Effect.png", (700, 700), effect)
    def small_gauge(draw, size):
        for row in range(10):
            rgb = colorsys.hsv_to_rgb(row / 10, 0.55, 1.0)
            draw.rectangle((0, row * 48 + 2, 321, row * 48 + 45),
                           fill="#" + "".join(f"{round(c * 255):02x}" for c in rgb))
    image("7_DanResult/Gauge_Small.png", (322, 480), small_gauge)
    image("7_DanResult/Gauge_Small_Base.png", (334, 53),
          lambda draw, size: draw.rectangle((1, 1, 332, 51), fill=DAN_WASH, outline=INK, width=1))
    image("7_DanResult/Gauge_Base.png", (1920, 1080), lambda draw, size: None)


def panel(draw, size):
    w, h = size
    draw.rounded_rectangle((2, 2, w-3, h-3), radius=16, fill="white", outline=INK, width=3)




def nameplate_artwork():
    # CNamePlate.tNamePlateDraw (0.5.3) cuts 54px rows of a 220-wide sheet.
    # 221x768 keeps the width (the 3rd ordinal stays visible) but makes the
    # engine take 768/12 = 64px rows, so the name at the fixed C# offsets fits
    # inside the dark band. The art is in pocket_simple_design_art.
    image("NamePlate.png", (221, 768), paint_nameplate, resample=Image.Resampling.BOX)


def combo_balloon_artwork():
    def plate(draw,size):
        for i,scale in enumerate((0.82,0.92,1.0)):
            left=i*270+135-125*scale
            draw.rounded_rectangle((left,8,i*270+135+125*scale,112),14,fill="white",outline=INK,width=2)
    image("5_Game/11_Balloon/Combo_1P.png",(810,120),plate)
    def numbers(draw,size):
        for row in range(2):
            for i in range(10):label(draw,(i*40+20,row*48+24),str(i),36)
        label(draw,(60,112),"コンボ",22)
    image("5_Game/11_Balloon/Number_Combo.png",(400,128),numbers)


def digits(path, cell, rows=1, columns=11, fill=INK, stroke=0):
    w, h = cell
    def paint(draw, size):
        for row in range(rows):
            for col in range(columns):
                word = str(col) if col < 10 else "+" if path.endswith(("Score.png", "Score_1P.png")) else "%" if path=="6_Result/Number.png" else ""
                label(draw, (col*w+w/2, row*h+h/2), word, int(h*.78), fill, stroke)
    image(path, (w*columns, h*rows), paint)


RANKS = (("D", "#8BA1AD"), ("C", "#B78358"), ("B", "#7499AC"),
         ("A", BLUE), ("S", "#A76CA4"), ("SS", GOLD), ("SSS", RED))


def crown_mark(draw, center, size, state, flash=0):
    """One original silhouette shared by every crown atlas; no borrowed art."""
    cx, cy = center
    w, h = size
    def point(x,y): return (cx+(x-.5)*w, cy+(y-.5)*h)
    fill = ("#9CB5C1", GOLD, "#F4D975")[state]
    if flash: fill = ("#CBDAE1", "#F4D985", "#FFF0BD")[state]
    vertices = tuple(point(x,y) for x,y in ((.05,.16),(.28,.42),(.5,.06),(.72,.42),(.95,.16),(.83,.94),(.17,.94)))
    shape = []
    # Round the actual contour, rather than relying on raster stroke joins
    # at the acute tips. Each quadratic corner is sampled before 8x coverage.
    for index,vertex in enumerate(vertices):
        neighbors=(vertices[index-1],vertices[(index+1)%len(vertices)])
        ends=[]
        for neighbor in neighbors:
            dx,dy=neighbor[0]-vertex[0],neighbor[1]-vertex[1]
            length=math.hypot(dx,dy)
            cut=min(w*.045,length*.22)
            ends.append((vertex[0]+dx*cut/length,vertex[1]+dy*cut/length))
        for step in range(9):
            t=step/8
            shape.append(tuple((1-t)**2*ends[0][axis]+2*t*(1-t)*vertex[axis]+t*t*ends[1][axis] for axis in (0,1)))
    draw.polygon(shape,fill=fill)
    if state == 2:
        # Clip a continuous spectrum to the same rounded silhouette as silver/gold.
        factor = draw.factor
        left, top = math.floor(cx-w/2), math.floor(cy-h/2)
        width, height = math.ceil(w*factor), math.ceil(h*factor)
        rainbow = Image.new("RGBA", (width,height))
        pixels = rainbow.load()
        for y in range(height):
            for x in range(width):
                hue = .82*max(0, min(1, (y/max(1,height-1)-.30)/.64))
                rgb = colorsys.hsv_to_rgb(hue, .70 if not flash else .55, 1.0)
                pixels[x,y] = tuple(round(channel*255) for channel in rgb)+(255,)
        mask = Image.new("L", rainbow.size)
        ImageDraw.Draw(mask).polygon([((x-left)*factor,(y-top)*factor) for x,y in shape],fill=255)
        draw.draw._image.paste(rainbow,(left*factor,top*factor),mask)
    draw.line((*shape,shape[0]),fill=INK,width=max(1.4,w*.035),joint="curve")
    draw.line((point(.19,.76),point(.81,.76)),fill=INK,width=max(1.2,w*.027))


def rank_mark(draw, center, diameter, rank, flash=0):
    cx,cy=center
    text,color=RANKS[rank]
    r=diameter/2
    draw.ellipse((cx-r,cy-r,cx+r,cy+r),fill="#F5FAFC" if flash else "white",outline=color,width=max(2,round(diameter*.09)))
    if rank==6:
        for index,color in enumerate((RED,GOLD,"#79A55A",BLUE,"#A76CA4",RED)):
            draw.arc((cx-r,cy-r,cx+r,cy+r),index*60-90,(index+1)*60-90,
                     fill=color,width=max(2,round(diameter*.09)))
    label(draw,(cx,cy),text,round(diameter*(.44 if len(text)==1 else .34 if len(text)==2 else .27)),INK)


def gauge_track(draw, size, mode, phase=0):
    """Shared rail geometry for play/result; fills crop at the engine's 2% steps."""
    w,h=size
    top,bottom=h*.24,h*.76
    step=w/GAUGE_STEPS
    if mode=="base":
        draw.rounded_rectangle((0,h*.15,w-1,h*.85),h*.15,fill="#F7FAFC",outline="#9BB0BB",width=1.25)
    for index in range(GAUGE_STEPS):
        if mode=="line": continue
        color={"base":"#DAE5EB","normal":RED,"clear":GOLD,"clear_base":"#F5E7B5"}.get(mode)
        if mode=="play": color=RED if index<39 else GOLD
        if mode=="rainbow":
            hue=(index/GAUGE_STEPS*.82+.04*math.sin(phase*math.tau/RAINBOW_FRAMES))%1
            color=tuple(round(c*255) for c in colorsys.hsv_to_rgb(hue,.52,.94))
        inset=max(.65,step*.1)
        draw.rounded_rectangle((index*step+inset,top,(index+1)*step-inset,bottom),1.1,fill=color)
    if mode=="line":
        draw.rounded_rectangle((0,h*.15,w-1,h*.85),h*.15,outline="#8EA5B1",width=1.25)
        # The first clear cell starts at 78%, matching the engine's norma-2 crop.
        draw.line((w*.78,h*.10,w*.78,h*.90),fill=INK,width=1.4)


def soul_mark(draw, center, active):
    x,y=center
    draw.ellipse((x-18,y-18,x+18,y+18),fill="white",outline=GOLD if active else "#9BB0BB",width=2)
    label(draw,(x,y),"魂",25,INK)


def gauge_halo(draw,size):
    for index in range(8):
        x=index*64+32
        pulse=(1+math.sin(index*math.tau/7))/2
        for radius,width,alpha in ((28,3,45+round(pulse*35)),(24,2,90+round(pulse*45))):
            draw.ellipse((x-radius,32-radius,x+radius,32+radius),outline=(230,184,61,alpha),width=width)


def gauge_artwork():
    for name,mode in (("1P_Base.png","base"),("1P.png","play"),("1P_Line.png","line")):
        image("5_Game/7_Gauge/"+name,GAME_GAUGE,lambda d,s,mode=mode:gauge_track(d,s,mode),supersample=4,resample=Image.Resampling.BOX)
    # 段位演奏の魂ゲージ（0.5.3 TextureLoader.cs:495-498 の 1P_Dan_*）。無いと段位でゲージが出ない。
    for name,mode in (("1P_Dan_Base.png","base"),("1P_Dan.png","play"),
                      ("1P_Dan_Clear_Base.png","clear_base"),("1P_Dan_Clear.png","clear")):
        image("5_Game/7_Gauge/"+name,GAME_GAUGE,lambda d,s,mode=mode:gauge_track(d,s,mode),supersample=4,resample=Image.Resampling.BOX)
    image("5_Game/7_Gauge/Clear.png",(700,68),lambda d,s: (
        label(d,(29,56),"クリア",12,"#8EA5B1"),label(d,(87,56),"クリア",12,INK)))
    image("5_Game/7_Gauge/Soul.png",(40,80),lambda d,s: [soul_mark(d,(20,20+row*40),row==0) for row in range(2)],supersample=4)
    image("5_Game/7_Gauge/Fire.png",(64*8,64),gauge_halo,supersample=4)
    for name,mode in (("Gauge_Base.png","base"),("Gauge_Clear_Base.png","clear_base"),("Gauge_Clear.png","clear"),("Gauge_Frame.png","line")):
        image("6_Result/"+name,RESULT_GAUGE,lambda d,s,mode=mode:gauge_track(d,s,mode),supersample=4,resample=Image.Resampling.BOX)
    def result_fill(d,s):
        gauge_track(d,RESULT_GAUGE,"normal")
        # CActResultParameterPanel.cs:406 picks the left cell below gauge 80 and
        # the right one at or above it. Nijiiro's Gauge.png has クリア in both
        # cells: the word names the clear line, not the outcome.
        label(d,(21,45),"クリア",11,INK)
        label(d,(63,45),"クリア",11,INK)
    image("6_Result/Gauge.png",(RESULT_GAUGE[0],55),result_fill,supersample=4)
    for phase in range(RAINBOW_FRAMES):
        for directory,size in (("5_Game/7_Gauge",GAME_GAUGE),("6_Result",RESULT_GAUGE)):
            image(f"{directory}/Rainbow/{phase}.png",size,lambda d,s,phase=phase:gauge_track(d,s,"rainbow",phase),supersample=4,resample=Image.Resampling.BOX)
    image("6_Result/Soul_Text.png",(120,40),lambda d,s:[soul_mark(d,(20+i*40,20),i>0) for i in range(3)],supersample=4)
    image("6_Result/Result_Soul_Fire.png",(64*8,64),gauge_halo,supersample=4)


def round_note(draw, cx, cy, radius, color):
    draw.ellipse((cx-radius,cy-radius,cx+radius,cy+radius),fill="#FFF5E5",outline=INK,width=3)
    rim = 8 if radius < 45 else 11
    draw.ellipse((cx-radius+rim,cy-radius+rim,cx+radius-rim,cy+radius-rim),fill=color)
    note_face(draw,cx,cy,radius-rim-2,hair=False)


def roll_strip(draw, x, radius, color):
    """OpenTaiko's head/body/tail columns, each 130 pixels wide."""
    top, bottom = 65-radius, 65+radius
    # One capsule silhouette keeps the straight outline tangent to the end cap.
    # A centred line stroke extended outside the arc and left a step at this seam.
    draw.rectangle((x+130,top,x+260,bottom),fill=INK)
    draw.ellipse((x+260-radius,top,x+260+radius,bottom),fill=INK)
    draw.rectangle((x+130,top+3,x+260,bottom-3),fill=color)
    draw.ellipse((x+260-radius+3,top+3,x+260+radius-3,bottom-3),fill=color)
    round_note(draw,x+64,65,radius,color)


def balloon_body(draw, mouth, bounds, color, neck=10):
    """Original pear-shaped balloon with a fixed mouth and rounded right end."""
    mx, cy = mouth
    left, top, right, bottom = bounds
    cx, rx, ry = (left+right)/2, (right-left)/2, (bottom-top)/2
    points=[(mx+12,cy-neck)]
    def curve(a,b,c):
        start=points[-1]
        for i in range(1,25):
            t=i/24;u=1-t
            points.append((u**3*start[0]+3*u*u*t*a[0]+3*u*t*t*b[0]+t**3*c[0],
                           u**3*start[1]+3*u*u*t*a[1]+3*u*t*t*b[1]+t**3*c[1]))
    curve((mx+34,cy-neck),(left,top),(cx,top))
    curve((cx+rx*.56,top),(right,cy-ry*.56),(right,cy))
    curve((right,cy+ry*.56),(cx+rx*.56,bottom),(cx,bottom))
    curve((left,bottom),(mx+34,cy+neck),(mx+12,cy+neck))
    draw.ellipse((mx,cy-14,mx+25,cy+14),fill=RED,outline=INK,width=3)
    draw.polygon(points,fill=color)
    draw.line(points+[points[0]],fill=INK,width=3,joint="curve")


def balloon_note(draw, x):
    # Standard 72px head; the second cell is a narrow neck and rounded bulb.
    balloon_body(draw,(x+95,65),(x+139,39,x+203,91),"#F87921",neck=11)
    draw.rectangle((x+95,52,x+110,78),fill="#F8AA35",outline=INK,width=3)
    draw.ellipse((x+29,30,x+99,100),fill="#FFF5E5",outline=INK,width=3)
    draw.ellipse((x+37,38,x+91,92),fill="#F8AA35")
    note_face(draw,x+64,65,23,hair=False)


def kusudama_note(draw, size):
    draw.line((65,4,65,20),fill=INK,width=4)
    draw.polygon(((42,103),(32,126),(62,116),(65,103),(74,126),(94,118),(84,98)),fill=RED)
    draw.ellipse((13,14,117,118),fill=GOLD,outline=INK,width=4)
    draw.line((65,17,65,114),fill=INK,width=3)
    draw.arc((25,26,105,106),200,265,fill="#FFF5E5",width=5)
    draw.line((116,65,237,65),fill=GOLD,width=8)
    draw.ellipse((231,57,247,73),fill=GOLD,outline=INK,width=3)


# くすだま（音符 9）。0.7 系の Kusudama/Script.lua が絵を描き、数字だけはエンジンが
# Kusudama_Number.png を Game_Kusudama_Number_X/Y に描く（roll.rs visit_hud: 下端基準、
# セル幅で字を送り、Game_Balloon_Balloon_Number_Scale 倍）。玉の絵（Idle/Open/Miss）は
# 高さ 412 のシートで、中心を KUSU_ORIGIN に置く。中心 y 206 = 高さの半分なので、
# シートの y がそのまま画面の y になる。
KUSU_ORIGIN = (640, 206)
KUSU_SHEET, KUSU_OPEN_SHEET = (320, 412), (640, 412)
KUSU_BALL_Y, KUSU_R = 190, 118
KUSU_HINGE_Y = KUSU_BALL_Y - KUSU_R
KUSU_PLATE = (102, 46)              # 数字の札の半幅・半高
KUSU_NUMBER_CELL = (64, 86)
KUSU_TEXT_SIZE, KUSU_TEXT_CENTER = (320, 100), (930, 98)  # 吹き出しのしっぽが玉の右上を指す
KUSU_SHADE = mix(GOLD, DAN_BROWN, .2)
KUSU_BLUSH = mix(RED, "#ffffff", .55)
KUSU_GRAY, KUSU_FADE = "#9cb5c1", .7   # 割れなかった玉は色が抜ける


def snug_digits(path, cell, ink, width, fill=INK, bold=0, outline=0, outline_fill="white", bottom=None):
    """Ten digit cells whose glyphs nearly fill the cell.

    The engine steps digits by the cell width (kusudama) or by an interval close
    to it (roll/balloon), so a narrow glyph in a wide cell reads as spaced out.
    `ink`/`width` bound the glyph including `bold`; `outline` is a halo outside
    that. `bottom` pins the glyph that many px above the cell bottom, else centred."""
    w, h = cell
    assert width + 2*outline <= w - 2 and ink + 2*outline <= h, path
    big = 400
    font = ImageFont.truetype(str(FONT), big)
    def mask(n, stroke):
        m = Image.new("L", (big*2, big*2))
        ImageDraw.Draw(m).text((big//2, big*3//2), str(n), font=font, anchor="ls", fill=255,
                               stroke_width=round(stroke), stroke_fill=255)
        return m
    plain = [mask(n, 0).getbbox() for n in range(10)]
    top, base = min(b[1] for b in plain), max(b[3] for b in plain)
    sy = (ink - 2*bold) / (base - top)
    sx = (width - 2*bold) / max(b[2]-b[0] for b in plain)
    glyph_top = h - bottom - ink + bold if bottom is not None else (h - ink)/2 + bold
    def paint(draw, size):
        canvas, f = draw.draw._image, draw.factor
        for n in range(10):
            for pad, color in ([(bold+outline, outline_fill)] if outline else []) + [(bold, fill)]:
                stroke = pad / sy
                m = mask(n, stroke)
                left, right = plain[n][0]-stroke, plain[n][2]+stroke
                crop = m.crop((round(left), round(top-stroke), round(right), round(base+stroke)))
                out = (max(1, round((right-left)*sx*f)), max(1, round((base-top+2*stroke)*sy*f)))
                layer = Image.new("RGBA", out, color)
                layer.putalpha(crop.resize(out, Image.Resampling.LANCZOS))
                x = n*w + w/2 - (right-left)*sx/2
                canvas.alpha_composite(layer, (round(x*f), round((glyph_top-pad)*f)))
    image(path, (w*10, h), paint)


def kusu_half(d, cx, side, mood, plate=True):
    """One hemisphere (side -1 left, 1 right) hinged on the seam at x=cx."""
    cy, r = KUSU_BALL_Y, KUSU_R
    tone = GOLD if side < 0 else KUSU_SHADE
    if mood == "miss": tone = mix(tone, KUSU_GRAY, KUSU_FADE)
    rim = [(cx+r*math.cos(math.radians(a)), cy+r*math.sin(math.radians(a)))
           for a in (range(90, 271, 3) if side < 0 else range(-90, 91, 3))]
    d.polygon(rim, fill=tone)
    if side < 0:
        d.arc((cx-r+17, cy-r+17, cx+r-17, cy+r-17), 196, 246, fill="#FFF5E5", width=7)
    d.line(rim+[rim[0]], fill=INK, width=4, joint="curve")
    if plate:
        pw, ph = KUSU_PLATE
        d.rounded_rectangle((cx-pw, cy-ph, cx, cy+ph) if side < 0 else (cx, cy-ph, cx+pw, cy+ph), 26,
                            fill="white", outline=INK, width=3, corners=(side < 0, side > 0, side > 0, side < 0))
    ex, ey = cx+side*36, cy-70
    if mood == "miss":
        d.ellipse((ex-5, ey-2, ex+5, ey+8), fill=INK)
        d.line((ex+side*11, ey-9, ex-side*9, ey-16), fill=INK, width=3)   # 困り眉: 内側が上がる
    else:
        d.arc((ex-12, ey-8, ex+12, ey+16), 205, 335, fill=INK, width=4.5)
        d.ellipse((cx+side*68-12, ey+8, cx+side*68+12, ey+18), fill=KUSU_BLUSH)


def kusu_cap(d, cx, color=RED):
    d.rounded_rectangle((cx-13, KUSU_HINGE_Y-9, cx+13, KUSU_HINGE_Y+5), 4, fill=color, outline=INK, width=2)


def kusu_closed(d, size, mood):
    cx, cy, r = size[0]/2, KUSU_BALL_Y, KUSU_R
    tint = (lambda c: mix(c, KUSU_GRAY, KUSU_FADE)) if mood == "miss" else (lambda c: c)
    # 失敗はひもが切れて縮れる。
    string = ((cx, KUSU_HINGE_Y), (cx, 40), (cx-6, 33), (cx+5, 26)) if mood == "miss" else ((cx, KUSU_HINGE_Y), (cx, 0))
    d.line(string, fill=INK, width=3, joint="curve")
    d.polygon(((cx-7, cy+r), (cx-24, cy+r+60), (cx+24, cy+r+60), (cx+7, cy+r)),
              fill=tint(RED), outline=INK, width=3)
    for x in (-10, 0, 10):
        d.line((cx+x*.5, cy+r+24, cx+x*1.4, cy+r+55), fill=tint(mix(RED, "#ffffff", .4)), width=2)
    for side in (-1, 1):
        kusu_half(d, cx, side, mood, plate=False)
    if mood == "miss":
        # 割れなかったときエンジンは数を描かない（0.7.0.7 は KusudamaCount=0）。札を出さず、への字口にする。
        # 口のまわりだけ割れ目を切る。通すと口がひげ・鼻に見える。
        for side in (-1, 1):
            tone = mix(GOLD if side < 0 else KUSU_SHADE, KUSU_GRAY, KUSU_FADE)
            d.rectangle((cx, cy-50, cx+side*3, cy-16) if side > 0 else (cx-3, cy-50, cx, cy-16), fill=tone)
        d.line((cx-20, cy-28, cx-7, cy-38, cx+7, cy-38, cx+20, cy-28), fill=INK, width=4.5, joint="curve")
        x, y = cx+72, cy-88  # 汗
        d.polygon(((x, y-10), (x+7, y+3), (x-7, y+3)), fill="#8fd0ea")
        d.ellipse((x-7, y-3, x+7, y+11), fill="#8fd0ea", outline=INK, width=2)
    else:
        pw, ph = KUSU_PLATE
        d.rounded_rectangle((cx-pw, cy-ph, cx+pw, cy+ph), 26, fill="white", outline=INK, width=3)
    d.ellipse((cx-9, cy+r-4, cx+9, cy+r+12), fill=tint(RED), outline=INK, width=3)
    kusu_cap(d, cx, tint(RED))


def kusu_open(d, size, frame):
    """Halves swing out on the hinge and a banner unrolls; frame 3 settles the overshoot."""
    canvas, f = d.draw._image, d.factor
    cx = size[0]/2
    angle, length = (18, 40, 60, 64)[frame], (64, 168, 252, 238)[frame]
    d.line((cx, 0, cx, KUSU_HINGE_Y), fill=INK, width=3)
    top = KUSU_HINGE_Y + 8
    banner = Image.new("RGBA", canvas.size)
    b = SmoothDraw(ImageDraw.Draw(banner), f)
    b.rectangle((cx-34, top, cx+34, top+270), fill="white", outline=INK, width=3)
    for i, char in enumerate("おめでとう"):
        label(b, (cx, top+46+i*40), char, 34, RED)
    ImageDraw.Draw(banner).rectangle((0, round((top+length)*f), banner.width, banner.height), fill=(0, 0, 0, 0))
    canvas.alpha_composite(banner)
    d.rounded_rectangle((cx-46, top+length-7, cx+46, top+length+7), 6, fill=DAN_BROWN, outline=INK, width=2)
    for side in (-1, 1):
        half = Image.new("RGBA", canvas.size)
        kusu_half(SmoothDraw(ImageDraw.Draw(half), f), cx, side, "idle", plate=False)
        # PIL の正の角度は反時計回り: 左半分は時計回りに開く。
        canvas.alpha_composite(half.rotate(side*angle, Image.Resampling.BICUBIC, center=(cx*f, KUSU_HINGE_Y*f)))
    kusu_cap(d, cx)


def kusu_glow(path, size, color, profile):
    """Radial alpha profile(distance 0..1 from the centre to the edge)."""
    def paint(d, s):
        canvas = d.draw._image
        gradient = Image.radial_gradient("L")
        edge = gradient.getpixel((255, 128))  # the 256px gradient reaches 255 at the corners, not the edge
        alpha = gradient.resize(canvas.size, Image.Resampling.BILINEAR)
        layer = Image.new("RGBA", canvas.size, color)
        layer.putalpha(alpha.point(lambda v: round(255*max(0, min(1, profile(min(1, v/edge)))))))
        canvas.alpha_composite(layer)
    image(path, size, paint)


def kusu_star(d, x, y, s, color):
    k = s*.22
    d.polygon(((x, y-s), (x+k, y-k), (x+s, y), (x+k, y+k), (x, y+s), (x-k, y+k), (x-s, y), (x-k, y-k)), fill=color)


def kusu_bubble(d, size):
    left, top, right, bottom, r = 26, 6, 314, 74, 34
    def corner(cx, cy, start):
        return [(cx+r*math.cos(math.radians(a)), cy+r*math.sin(math.radians(a))) for a in range(start, start+91, 6)]
    path = (corner(left+r, top+r, 180) + corner(right-r, top+r, 270) + corner(right-r, bottom-r, 0)
            + [(92, bottom), (8, 96), (62, bottom)] + corner(left+r, bottom-r, 90))
    d.polygon(path, fill="white")
    d.line(path+[path[0]], fill=INK, width=3, joint="curve")
    font = ImageFont.truetype(str(FONT), 30)
    head, tail = "連打", "で割ろう！"
    start = (left+right)/2 - (font.getlength(head)+font.getlength(tail))/2
    label(d, (start+font.getlength(head)/2, 40), head, 30, RED)
    label(d, (start+font.getlength(head)+font.getlength(tail)/2, 40), tail, 30, INK)


KUSU_SCRIPT = '''-- Pocket Simple のくすだま。座標は 1280x720。残り回数はエンジンが札の上に描く。
local state = 0  -- 0 なし, 1 登場, 2 待機, 3 割れた, 4 割れなかった
local t = 0
local ox, oy = @OX@, @OY@
local bx, by = @OX@, @BY@
local tx, ty = @TX@, @TY@
local pieces = {}

local function clamp(v, lo, hi) return math.max(lo, math.min(hi, v)) end
local function ramp(a, b, v) local x = clamp((v - a) / (b - a), 0, 1) return x * x * (3 - 2 * x) end
local function put(name, x, y, sx, sy, opacity)
    func:SetOpacity(clamp(opacity, 0, 255), name)
    func:SetScale(sx, sy, name)
    func:DrawGraphCenter(x, y, name)
end

function kusuIn() state = 1 t = 0 end
function kusuBroke() state = 3 t = 0 end
function kusuMiss() state = 4 t = 0 end

function init()
    func:AddGraph("Kusudama_Back.png")
    func:AddGraph("Kusudama_Idle.png")
    func:AddGraph("Kusudama_Open_0.png")
    func:AddGraph("Kusudama_Open_1.png")
    func:AddGraph("Kusudama_Open_2.png")
    func:AddGraph("Kusudama_Open_3.png")
    func:AddGraph("Kusudama_Miss.png")
    func:AddGraph("Text.png")
    func:AddGraph("Effect_0.png")
    func:SetBlendMode("Add", "Effect_0.png")
    func:AddGraph("Effect_1.png")
    func:SetBlendMode("Add", "Effect_1.png")
    func:AddGraph("Effect_2.png")
    func:SetBlendMode("Add", "Effect_2.png")
    func:AddGraph("Confetti_0.png")
    func:AddGraph("Confetti_1.png")
    func:AddGraph("Confetti_2.png")
    func:AddGraph("Confetti_3.png")
    func:AddGraph("Confetti_4.png")
    for i = 1, 30 do
        local a = i * 2.39996
        local speed = 320 + ((i * 0.618034) % 1) * 380
        pieces[i] = {
            name = "Confetti_" .. tostring(i % 5) .. ".png",
            vx = math.cos(a) * speed,
            vy = math.sin(a) * speed * 0.8 - 330,
            spin = 9 + (i % 7) * 1.6,
            phase = i * 1.3,
        }
    end
    state = 0
end

function update()
    t = t + deltaTime
    if state == 1 and t >= 0.55 then
        state = 2
        t = 0
    elseif state == 3 and t >= 0.85 then
        state = 0
    elseif state == 4 and t >= 0.65 then
        state = 0
    end
end

function draw()
    if state == 0 then return end
    local back = 210
    if state == 1 then back = 210 * ramp(0, 0.2, t)
    elseif state == 3 then back = 210 * (1 - ramp(0.45, 0.85, t))
    elseif state == 4 then back = 210 * (1 - ramp(0.1, 0.5, t)) end
    put("Kusudama_Back.png", bx, by, 4, 4, back)

    if state == 1 or state == 2 then
        -- 上から落ちてきて、ぷるんと弾んでから、ゆっくり伸び縮みする。
        local y, sx, sy, glow = 0, 1, 1, 1
        if state == 1 then
            y = -330 * math.exp(-7 * t) * math.cos(9 * t)
            if t > 0.17 then
                local j = 0.09 * math.exp(-8 * (t - 0.17)) * math.sin(20 * (t - 0.17))
                sx, sy = 1 + j, 1 - j
            end
            glow = ramp(0.12, 0.4, t)
        else
            local b = 0.018 * math.sin(t * math.pi * 2.8)
            sx, sy = 1 + b, 1 - b
        end
        put("Effect_0.png", bx, by + y, 1, 1, (110 + 40 * math.sin(t * 4)) * glow)
        put("Kusudama_Idle.png", ox, oy + y, sx, sy, 255)
        put("Effect_1.png", bx, by + y, 1, 1, (150 + 100 * math.sin(t * 7)) * glow)
        put("Effect_1.png", bx, by + y, -1, 1, (150 - 100 * math.sin(t * 7)) * glow)
        local pop = 1
        local hop = 0
        if state == 1 then pop = ramp(0.18, 0.4, t) else hop = math.abs(math.sin(t * math.pi * 1.6)) * 6 end
        local s = 0.6 + 0.4 * pop + 0.12 * math.sin(pop * math.pi)
        put("Text.png", tx, ty - hop, s, s, 255 * pop)
    elseif state == 3 then
        -- 割れる: 開いて、光が広がり、紙吹雪が舞って消える。
        local frame = math.min(3, math.floor(t / 0.05))
        local p = 1 + 0.06 * math.sin(clamp(t / 0.16, 0, 1) * math.pi)
        put("Kusudama_Open_" .. tostring(frame) .. ".png", ox, oy, p, p, 255 * (1 - ramp(0.6, 0.85, t)))
        local burst = 1 - (1 - clamp(t / 0.45, 0, 1)) ^ 3
        put("Effect_2.png", bx, by, 0.45 + 1.25 * burst, 0.45 + 1.25 * burst, 255 * (1 - ramp(0.08, 0.45, t)))
        put("Effect_1.png", bx, by, 1 + 0.9 * t, 1 + 0.9 * t, 255 * (1 - ramp(0.2, 0.6, t)))
        if t > 0.02 then
            local c = t - 0.02
            local fade = 255 * (1 - ramp(0.55, 0.83, c))
            for i = 1, #pieces do
                local piece = pieces[i]
                local flip = math.cos(c * piece.spin * 1.4 + piece.phase)
                if math.abs(flip) < 0.2 then flip = (flip < 0) and -0.2 or 0.2 end
                put(piece.name, bx + piece.vx * c + math.sin(c * piece.spin + piece.phase) * 10,
                    by + piece.vy * c + 900 * c * c, flip, 1, fade)
            end
        end
    elseif state == 4 then
        -- 割れない: しょんぼり沈んでから、ひもが切れて落ちる。
        local sag = ramp(0, 0.14, t)
        local y = 8 * sag
        if t > 0.14 then y = y + 1500 * (t - 0.14) ^ 2 end
        put("Kusudama_Miss.png", ox, oy + y, 1 + 0.03 * sag, 1 - 0.05 * sag, 255 * (1 - ramp(0.3, 0.62, t)))
    end
end
'''


def kusudama_artwork():
    base = "5_Game/11_Balloon/Kusudama/"
    image(base+"Kusudama_Idle.png", KUSU_SHEET, lambda d, s: kusu_closed(d, s, "idle"))
    image(base+"Kusudama_Miss.png", KUSU_SHEET, lambda d, s: kusu_closed(d, s, "miss"))
    for frame in range(4):
        image(base+f"Kusudama_Open_{frame}.png", KUSU_OPEN_SHEET, lambda d, s, frame=frame: kusu_open(d, s, frame))
    # 背景は 320x180 を 4 倍で敷く。玉のまわりだけ白くかすませて、レーンの上でも玉を立たせる。
    kusu_glow(base+"Kusudama_Back.png", (320, 180), "#ffffff", lambda x: .85*(1-x)**1.6)
    kusu_glow(base+"Effect_0.png", (400, 400), (255, 206, 96), lambda x: .75*max(0, 1-abs(x-.72)/.22)**2)
    def sparkles(d, s):
        for angle, distance, size in ((-160, 178, 16), (-128, 205, 24), (-96, 226, 12), (-58, 196, 20),
                                      (-24, 214, 14), (14, 186, 22), (48, 206, 12), (132, 192, 14),
                                      (166, 170, 20), (196, 214, 12)):
            x = s[0]/2 + distance*math.cos(math.radians(angle))
            y = s[1]/2 + distance*math.sin(math.radians(angle))
            kusu_star(d, x, y, size, (255, 240, 190, 235))
            d.ellipse((x-size*.18, y-size*.18, x+size*.18, y+size*.18), fill=(255, 255, 255, 255))
    image(base+"Effect_1.png", (560, 480), sparkles)
    def burst(d, s):
        cx, cy = s[0]/2, s[1]/2
        for i in range(16):
            a, reach = math.radians(i*22.5+11.25), 300 if i % 2 == 0 else 220
            spread = math.radians(5)
            d.polygon(((cx+70*math.cos(a-spread), cy+70*math.sin(a-spread)), (cx+reach*math.cos(a), cy+reach*math.sin(a)),
                       (cx+70*math.cos(a+spread), cy+70*math.sin(a+spread))), fill=(255, 226, 140, 170))
            b = math.radians(i*22.5)
            d.ellipse((cx+260*math.cos(b)-6, cy+260*math.sin(b)-6, cx+260*math.cos(b)+6, cy+260*math.sin(b)+6), fill=(255, 250, 220, 220))
        d.ellipse((cx-130, cy-130, cx+130, cy+130), outline=(255, 240, 200, 170), width=10)
    image(base+"Effect_2.png", (640, 640), burst)
    # 紙吹雪は通常合成。Add だと明るい紙の地で白く飛ぶ。
    shapes = (lambda d: d.rounded_rectangle((8, 2, 24, 30), 3, fill=RED),
              lambda d: d.rounded_rectangle((8, 2, 24, 30), 3, fill=BLUE),
              lambda d: d.ellipse((5, 5, 27, 27), fill=GOLD),
              lambda d: d.rounded_rectangle((10, 1, 22, 31), 3, fill="#6c9d4c"),
              lambda d: d.polygon(((16, 3), (29, 27), (3, 27)), fill="#e7799a"))
    for index, shape in enumerate(shapes):
        image(base+f"Confetti_{index}.png", (32, 32), lambda d, s, shape=shape: shape(d))
    image(base+"Text.png", KUSU_TEXT_SIZE, kusu_bubble)
    snug_digits(base+"Kusudama_Number.png", KUSU_NUMBER_CELL, 64, 50, bold=1, outline=4)
    script = (KUSU_SCRIPT.replace("@OX@", str(KUSU_ORIGIN[0])).replace("@OY@", str(KUSU_ORIGIN[1]))
              .replace("@BY@", str(KUSU_BALL_Y)).replace("@TX@", str(KUSU_TEXT_CENTER[0]))
              .replace("@TY@", str(KUSU_TEXT_CENTER[1])))
    (DEST/"Graphics"/base/"Script.lua").write_text(script, encoding="utf-8")


def loading_artwork():
    def background(d,s):
        d.rectangle((0,0,1280,720),fill=PAPER)
        d.rectangle((0,0,640,7),fill=RED)
        d.rectangle((640,0,1280,7),fill=BLUE)
        for x,color in ((94,RED),(1186,BLUE)):
            d.ellipse((x-40,320,x+40,400),outline=color,width=3)
            d.ellipse((x-28,332,x+28,388),outline="#D2E3E9",width=2)
    for name in ("Fade.png","Bg.png","Bg_Wait.png"):
        image("4_SongLoading/"+name,CANVAS,background,supersample=2)
    image("4_SongLoading/Plate.png",(920,180),lambda d,s:
          d.rounded_rectangle((1,1,918,178),18,fill="white"))


def play_options_artwork():
    # Legacy actor coordinates: labels start at y=379; each row advances 40.8px.
    base = "3_SongSelect/Difficulty_Select/"
    def background(draw, size):
        draw.rounded_rectangle((4, 334, 415, 711), 16, fill=INK)
        label(draw, (210, 353), "演奏オプション", 22, "white")
        for row in range(7):
            y = 412 + row * 40.8
            draw.line((16, y, 403, y), fill="#34515F", width=1)
    image(base + "Difficulty_Option.png", (420, 720), background)
    # The actor translates the whole selector by the active row's interval.
    image(base + "Difficulty_Option_Select.png", (420, 414), lambda d, s:
          d.rounded_rectangle((9, 373, 410, 411), 8, fill="#356477",
                              outline="#87CADF", width=2))


def balloon_artwork():
    def breaking(draw,size,phase):
        # Match the reference's five inflation envelopes, preserving padding.
        bounds=[(42,111,105,176),(40,100,131,183),(43,91,154,195),
                (42,67,196,220),(40,57,203,227)]
        if phase==5:
            for segment in range(8):
                angle=segment*45
                draw.arc((17,44,224,239),angle+5,angle+35,fill=INK,width=3)
            return
        color=["#F87921","#F99A25","#F8BE31","#F6D744","#FFF2A1"][phase]
        rect=bounds[phase]
        balloon_body(draw,(12,143),rect,color)
        left,top,right,bottom=rect
        draw.arc((left+10,top+10,right-10,bottom-10),220,275,fill="#FFF8D9",width=4)
    for phase in range(6):
        image(f"5_Game/11_Balloon/Breaking_{phase}.png",(280,280),lambda d,s,phase=phase: breaking(d,s,phase))
    def counter(draw,size):
        draw.rounded_rectangle((5,52,190,132),20,fill="#FFF5E5",outline=INK,width=4)
        label(draw,(99,28),"あと",25,INK)
    image("5_Game/11_Balloon/Balloon.png",(200,160),counter)
    def roll(draw,size):
        for phase in range(5):
            x=phase*334
            draw.rounded_rectangle((x+8,24,x+270,153),22,fill="#FFF5E5",outline=INK,width=4)
            label(draw,(x+139,52),"連打",28,INK)
    image("5_Game/11_Balloon/Roll.png",(334*5,204),roll)
    # 連打は 55px 送り・等倍、風船は 55px 送り・0.879 倍（Game_Balloon_Number_Interval/Scale）。
    # 字幅 44 で両方とも字の間が 7〜13px。下に寄せて、連打の「連打」の字と重ならない。
    snug_digits("5_Game/11_Balloon/Number_Roll.png",(63,75),54,44,bold=1.5,bottom=3)
    kusudama_artwork()


def face_shapes(hair_enabled=True):
    """One 512-unit face for both the SVG icon and raster note cells."""
    angle = math.asin(79/160)
    hair = [(256+160*math.cos(t),256+160*math.sin(t))
            for t in (math.pi+angle+(math.pi-2*angle)*i/48 for i in range(49))]
    hair += [(385,165),(369,180),(344,160),(323,177),(299,157),
             (276,175),(256,157),(236,175),(213,157),(189,177),
             (168,160),(143,180),(127,165)]
    if hair_enabled:
        yield "polygon", hair, 0, "#292B2C"
    def curve(a,b,c):
        return [((1-t)**2*a[0]+2*(1-t)*t*b[0]+t*t*c[0],
                 (1-t)**2*a[1]+2*(1-t)*t*b[1]+t*t*c[1]) for t in (i/24 for i in range(25))]
    for a,b,c,w in (((169,222),(193,213),(217,219),15),
                    ((295,219),(319,213),(343,222),15),
                    ((171,259),(193,247),(215,258),10),
                    ((297,258),(319,247),(341,259),10),
                    ((194,255),(194,260),(194,265),13),
                    ((318,255),(318,260),(318,265),13),
                    ((224,323),(256,345),(288,323),11)):
        yield "line", curve(a,b,c), w, "#39302C"


def note_face(draw, cx, cy, radius, hair=True):
    scale = radius/160
    for kind, points, width, color in face_shapes(hair):
        points = [(cx+(x-256)*scale,cy+(y-256)*scale) for x,y in points]
        if kind == "polygon":
            draw.polygon(points,fill=color)
        else:
            draw.line(points,fill=color,width=max(1,round(width*scale)))
            r = width*scale/2
            for x,y in (points[0],points[-1]):
                draw.ellipse((x-r,y-r,x+r,y+r),fill=color)


def character_artwork():
    """A fixed cutout rig: every pose uses these exact head/clothes/limb pixels."""
    factor = 4
    outline, skin, shirt, shorts = "#292E38", "#CB9378", "#343746", "#F7F5EE"
    def part(size, paint):
        im = Image.new("RGBA",tuple(v*factor for v in size))
        paint(SmoothDraw(ImageDraw.Draw(im),factor))
        return im
    head = part((168,172),lambda d:(
        d.ellipse((5,76,27,111),fill=skin,outline=outline,width=4),
        d.ellipse((141,76,163,111),fill=skin,outline=outline,width=4),
        d.rounded_rectangle((16,20,152,160),radius=58,fill=skin,outline=outline,width=4),
        note_face(d,84,88,68),
        d.line((84,98,81,108,87,108),fill="#A8705C",width=3)))
    torso = part((112,116),lambda d:(
        d.rounded_rectangle((42,0,70,34),radius=10,fill=skin,outline=outline,width=4),
        d.rounded_rectangle((14,23,98,111),radius=23,fill=shirt,outline=outline,width=4),
        d.arc((37,14,75,41),0,180,fill=outline,width=4),
        d.arc((40,15,72,35),0,180,fill="#686A76",width=2)))
    pants = part((92,51),lambda d:(
        d.rounded_rectangle((4,3,88,47),radius=9,fill=shorts,outline=outline,width=4),
        d.line((46,25,46,46),fill=outline,width=4),
        d.line((12,13,80,13),fill="#D1D0CA",width=2)))
    arm = part((72,100),lambda d:(
        d.rounded_rectangle((24,20,48,79),radius=12,fill=skin,outline=outline,width=4),
        d.rounded_rectangle((18,4,54,36),radius=12,fill=shirt,outline=outline,width=4),
        d.line((23,32,49,32),fill="#676A78",width=2),
        d.ellipse((21,65,51,94),fill=skin,outline=outline,width=4),
        d.arc((27,72,44,88),20,100,fill="#A8705C",width=2)))
    leg = part((54,72),lambda d:(
        d.rounded_rectangle((16,4,38,51),radius=10,fill=skin,outline=outline,width=4),
        d.rounded_rectangle((8,43,46,65),radius=10,fill=shirt,outline=outline,width=4),
        d.line((12,58,42,58),fill=shorts,width=4)))
    def paste_at(canvas, image, at):
        canvas.alpha_composite(image,tuple(round(v*factor) for v in at))
    def limb(canvas, image, at, pivot, angle):
        # Keep one fixed joint and rotate the whole original cutout around it.
        tile=Image.new("RGBA",(240*factor,240*factor))
        paste_at(tile,image,(120-pivot[0],120-pivot[1]))
        tile=tile.rotate(angle,resample=Image.Resampling.BICUBIC)
        paste_at(canvas,tile,(at[0]-120,at[1]-120))
    def pose(style,t):
        wave=math.sin(t*math.tau)
        bob=3*(1-math.cos(t*math.tau))
        left,right=-14+7*wave,14-7*wave
        leg_l,leg_r=0,0
        if style in ("dance","max"):
            left,right=-65-28*wave,65-28*wave
            leg_l,leg_r=8*wave,-8*wave
            bob=7*(1-math.cos(t*math.tau))
        elif style=="cheer":
            left,right=-145+9*wave,145-9*wave
            bob=6*(1-math.cos(t*math.tau))
        elif style=="wave":
            right=145+15*wave
        elif style=="select":
            # A complete gesture starts and ends at the resting pose.
            gesture=math.sin(math.pi*t)**2
            left,right=-14,14+131*gesture
            bob=-4*gesture
        elif style=="jump":
            jump=math.sin(math.pi*t)
            left,right=-14-125*jump,14+125*jump
            bob=-24*jump
        elif style=="down":
            left,right=-8,8
            bob=10+3*wave
        elif style=="hit":
            left,right=-65-25*wave,65-25*wave
        canvas=Image.new("RGBA",(360*factor,360*factor))
        limb(canvas,leg,(163,280+bob),(27,10),leg_l)
        limb(canvas,leg,(197,280+bob),(27,10),leg_r)
        limb(canvas,arm,(140,211+bob),(36,15),left)
        limb(canvas,arm,(220,211+bob),(36,15),right)
        paste_at(canvas,torso,(124,172+bob))
        paste_at(canvas,pants,(134,255+bob))
        paste_at(canvas,head,(96,29+bob))
        return canvas
    root=DEST/"Graphics/11_Characters/0"
    root.mkdir(parents=True,exist_ok=True)
    # Durations and source resolution belong to the character, not the skin.
    cfg={"Name":"Pocket", "Chara_Resolution":"1280,720", "Menu_Offset":"0,-8", "Result_Offset":"0,-8",
         "Game_Chara_X":"0,0", "Game_Chara_Y":"0,537",
         "Game_Chara_Balloon_X":"0,0", "Game_Chara_Balloon_Y":"0,537",
         "Game_Chara_Balloon_Timer":"40", "Game_Chara_Balloon_Delay":"240",
         "Game_Chara_Kusudama_X":"140", "Game_Chara_Kusudama_Y":"280"}
    groups={
        "Normal":("idle",12),"Clear":("wave",12),"Clear_Max":("cheer",16),
        "GoGo":("dance",16),"GoGo_Max":("max",16),
        "GoGoStart":("jump",12),"GoGoStart_Clear":("jump",12),"GoGoStart_Max":("jump",12),
        "Clearin":("jump",12),"Clearout":("idle",12),"Soulin":("cheer",12),"Soulout":("idle",12),
        "10combo":("wave",12),"10combo_Max":("cheer",12),
        "MissIn":("down",8),"MissDownIn":("down",8),"Miss":("down",12),"MissDown":("down",12),"Return":("wave",12),
        "Menu_Loop":("idle",24),"Menu_Select":("select",24),"Menu_Start":("jump",16),
        "Result_Normal":("idle",24),"Result_Clear":("cheer",24),"Result_Failed_In":("down",12),"Result_Failed":("down",24),
        "Balloon_Breaking":("hit",12),"Balloon_Broke":("cheer",16),"Balloon_Miss":("down",12),
        "Kusudama_Breaking":("hit",12),"Kusudama_Broke":("cheer",16),"Kusudama_Miss":("down",12),"Kusudama_Idle":("idle",12)}
    for folder,(style,count) in groups.items():
        menu=folder.startswith("Menu_"); result=folder.startswith("Result_")
        size,scale,center,feet=((300,252),.72,150,244) if menu or result else ((320,184),.49,211,180)
        target=root/folder;target.mkdir(exist_ok=True)
        for index in range(count):
            t=index/(count-1) if style in ("jump","select") else index/count
            drawing=pose(style,t)
            scaled=drawing.convert("RGBa").resize((round(360*factor*scale),)*2,Image.Resampling.LANCZOS).convert("RGBA")
            canvas=Image.new("RGBA",tuple(v*factor for v in size))
            paste_at(canvas,scaled,(center-180*scale,feet-340*scale))
            canvas=canvas.convert("RGBa").resize(size,Image.Resampling.BOX).convert("RGBA")
            canvas.save(target/f"{index}.png",optimize=True)
        if menu or result:
            cfg[f"Chara_{folder}_AnimationDuration"]=str(count*(16 if folder=="Menu_Select" else 40))
    # Motion names follow the current OpenTaiko character contract.
    for name in ("Normal","Clear","GoGo","GoGoMax","ClearMax","GoGoStart","GoGoStartClear","GoGoStartMax",
                 "ClearIn","ClearOut","SoulIn","SoulOut","10Combo","10ComboMax","Miss","MissDown","MissIn","MissDownIn","Return"):
        cfg[f"Game_Chara_Beat_{name}"]="1"
    (root/"CharaConfig.txt").write_text("\n".join(f"{k}={v}" for k,v in cfg.items())+"\n",encoding="utf-8")
    # Preserve the unchanged source cutouts for review and future animation work.
    sources=root/"Source"
    sources.mkdir(exist_ok=True)
    for name,im in (("Head",head),("Shirt",torso),("Shorts",pants),("Arm",arm),("Leg",leg)):
        im.save(sources/f"{name}.png",optimize=True)


def generate_face_icon():
    import xml.etree.ElementTree as ET
    ET.register_namespace("", "http://www.w3.org/2000/svg")
    def tag(name): return "{http://www.w3.org/2000/svg}"+name
    svg = ET.Element(tag("svg"),width="512",height="512",viewBox="0 0 512 512",
                     role="img", attrib={"aria-labelledby":"title desc"})
    ET.SubElement(svg,tag("title"),id="title").text="TJA Pocket — 微笑む太鼓"
    ET.SubElement(svg,tag("desc"),id="desc").text="短髪と細い目、控えめな笑顔の肌色の太鼓。背景は透明。"
    ET.SubElement(svg,tag("circle"),cx="256",cy="256",r="188",fill="#FFF5E5")
    ET.SubElement(svg,tag("circle"),cx="256",cy="256",r="160",fill="#D39775")
    for kind, points, width, color in face_shapes():
        attrs={"points":" ".join(f"{x:.3f},{y:.3f}" for x,y in points)}
        if kind=="polygon": attrs["fill"]=color
        else: attrs.update(
            {"fill":"none","stroke":color,"stroke-width":str(width),
             "stroke-linecap":"round","stroke-linejoin":"round"})
        ET.SubElement(svg,tag("polygon" if kind=="polygon" else "polyline"),attrs)
    target=ROOT/"design/app-icon/drum-face-v4.svg"
    target.parent.mkdir(parents=True,exist_ok=True)
    ET.indent(svg)
    target.write_text(ET.tostring(svg,encoding="unicode")+"\n",encoding="utf-8")


def generate_notes():
    def notes(draw, size):
        # Judge frame: the reference's outer ring only. The previous second,
        # inner ring read as a double circle whenever no note covered it.
        draw.ellipse((11,12,117,118),outline="#8BA1AD",width=3)
        for col in range(1,5):
            color = RED if col in (1,3) else BLUE
            radius = 35 if col < 3 else 53
            cx = col*NOTE_CELL+NOTE_CELL//2-1
            round_note(draw,cx,65,radius,color)
        balloon_note(draw, 11*NOTE_CELL)
    image("5_Game/Notes.png", (13*NOTE_CELL,NOTE_CELL), notes)
    target = DEST/"Graphics/5_Game/Notes.png"
    row = Image.open(target).convert("RGBA")
    # Supersample each capsule together so its straight body and curved cap
    # share the same coverage at their boundary; retain the other note artwork.
    for first,radius in ((5,35),(8,53)):
        factor=8
        strip=Image.new("RGBA",(3*NOTE_CELL*factor,NOTE_CELL*factor))
        roll_strip(SmoothDraw(ImageDraw.Draw(strip),factor),0,radius,"#f1be38")
        strip=strip.convert("RGBa").resize((3*NOTE_CELL,NOTE_CELL),Image.Resampling.BOX).convert("RGBA")
        row.paste(strip,(first*NOTE_CELL,0))
    # The body is stretched by the renderer. Atlas resampling against the
    # transparent head cell must not turn its boundary into a translucent band.
    for column in (6,9):
        x=column*NOTE_CELL
        for edge,source in ((x,x+4),(x+NOTE_CELL-4,x+NOTE_CELL-5)):
            row.paste(row.crop((source,0,source+1,NOTE_CELL)).resize((4,NOTE_CELL)),(edge,0))
    # OpenTaiko reserves row 3 for flying notes even with idle animation off.
    sheet = Image.new("RGBA",(row.width,NOTE_CELL*4))
    for index in range(4): sheet.paste(row,(0,index*NOTE_CELL))
    sheet.save(target,optimize=True)
    generate_face_icon()


def lane_flashes():
    # OpenTaiko 0.5.3 draws these full-lane textures at the lane origin and
    # fades them with CTexture.Opacity (LaneFlash.cs:47-49), so the artwork is a
    # uniform tint: a horizontal gradient would make the right half invisible.
    for name, rgb in (("Red", (239,90,68)), ("Blue", (64,170,220)), ("Yellow", (255,224,124))):
        def paint(draw, size, rgb=rgb):
            for y in range(size[1]):
                # Slightly denser near the judge line, still even left to right.
                alpha = round(150 - 40 * y / max(1, size[1]-1))
                draw.line((0,y,size[0]-1,y),fill=(*rgb,alpha))
        image("5_Game/12_Lane/"+name+".png", (931,130), paint)


def effects():
    def rings(draw, size, frames, cell, rgb, rows=1):
        for row in range(rows):
            for i in range(frames):
                age = i / max(1, frames-1)
                radius = 54 + age*35
                center = (i*cell+cell/2, row*cell+cell/2)
                color = (*(rgb if row%2==0 else (225,242,255)), round(185*(1-age)))
                draw.ellipse((center[0]-radius,center[1]-radius,center[0]+radius,center[1]+radius),
                             outline=color,width=max(1,round(7*(1-age))))
    image("5_Game/10_Effects/Hit/Explosion.png",(192*7,192*4),lambda d,s: rings(d,s,7,192,(230,184,61),4))
    image("5_Game/10_Effects/Hit/Explosion_Big.png",(192,192),lambda d,s: d.ellipse((13,13,179,179),outline=(230,184,61,90),width=6))
    for kind, rgb in (("Great",(230,184,61)),("Good",(225,242,255))):
        # 判定枠（Notes.png の 130px 円）と同じ半径から広がる。小さいと二重の円に見える。
        for suffix, radius in (("",57),("_Big",65)):
            for i in range(15):
                def face(d,s,i=i,radius=radius,rgb=rgb):
                    r=radius+8+i*2
                    d.ellipse((96-r,96-r,96+r,96+r),outline=(*rgb,round(150*(1-i/15))),width=3)
                image(f"5_Game/10_Effects/Hit/{kind}{suffix}/{i}.png",(192,192),face)
    def soul_flash(d,s):
        for i in range(12):
            r=8+i*1.8
            d.ellipse((i*64+32-r,32-r,i*64+32+r,32+r),outline=(230,184,61,round(180*(1-i/12))),width=3)
    image("5_Game/ChipEffect.png",(64*12,64),soul_flash)
    image("5_Game/7_Gauge/1P_Explosion.png",(64*12,64),soul_flash)
    image("5_Game/10_Effects/Fire.png",(160*7,160),lambda d,s: [d.arc((i*160+18,18,i*160+142,142),210,510,
        fill=(230,184,61,110+int(30*math.sin(i*math.tau/7))),width=5) for i in range(7)])
    image("5_Game/10_Effects/GoGoSplash.png",(160*12,180),lambda d,s: [d.arc((i*160+8,12,i*160+152,156),190,350,
        fill=(230,184,61,round(180*(1-i/12))),width=8) for i in range(12)])
    # GPU-supported, stationary background. Three draws; no per-frame asset work.
    directory="5_Game/5_Background/Normal/Up/0/"
    image(directory+"Paper.png",(CANVAS[0],JUDGE_ORIGIN[1]),lambda d,s: None,PAPER)
    image(directory+"Accent.png",(CANVAS[0],4),lambda d,s: None,GOLD)
    script=DEST/"Graphics"/directory/"Script.lua"
    script.write_text(f'''local elapsed = 0
function init()
    func:AddGraph("Paper.png")
    func:AddGraph("Accent.png")
end
function update() elapsed = elapsed + deltaTime * (bpm[0] or 120) / 60 end
function draw()
    func:DrawGraph(0, 0, "Paper.png")
    func:SetOpacity(((isGogo and isGogo[0]) and 135 or 55) + 25 * math.sin(elapsed * math.pi * 2), "Accent.png")
    func:DrawGraph(0, {JUDGE_ORIGIN[1]-4}, "Accent.png")
end
''',encoding="utf-8")
    directory="5_Game/5_Background/Normal/Down/0/"
    # Continue beneath the lane as well: fractional device scales can leave a
    # pixel between independently rasterized lane/taiko rectangles.
    image(directory+"Paper.png",(CANVAS[0],CANVAS[1]-JUDGE_ORIGIN[1]),lambda d,s: None,PAPER)
    (DEST/"Graphics"/directory/"Script.lua").write_text(f'''function init() func:AddGraph("Paper.png") end
function update() end
function draw() func:DrawGraph(0, {JUDGE_ORIGIN[1]}, "Paper.png") end
''',encoding="utf-8")
    image("Tile_Black.png",(64,64),lambda d,s: None,"#000000")
    for mode,text in (("ClearFailed","演奏終了"),("Clear","クリア"),("FullCombo","フルコンボ"),("AllPerfect","全良")):
        directory=f"5_Game/9_End/{mode}/"
        accent = {"ClearFailed":"#92AAB6","Clear":BLUE,"FullCombo":GOLD,"AllPerfect":RED}[mode]
        def banner(draw,size,text=text,mode=mode,accent=accent):
            w,h=size
            accent=GOLD if mode=="AllPerfect" else accent
            draw.rounded_rectangle((8,14,w-9,h-7),radius=18,fill=(25,53,68,24))
            draw.rounded_rectangle((8,6,w-9,h-15),radius=18,fill="#FFFFFF",outline=accent,width=2)
            draw.line((40,8,w-40,8),fill=accent,width=3)
            label(draw,(w/2,60),text,54,INK)
            for x in (72,w-72):
                draw.line((x-20,61,x+20,61),fill=accent,width=2)
                draw.line((x,41,x,81),fill=accent,width=2)
                draw.ellipse((x-5,56,x+5,66),fill=accent)
            draw.line((w/2-44,99,w/2+44,99),fill=accent,width=2)
        image(directory+"Banner.png",(800,132),banner,supersample=4)
        image(directory+"Rays.png",(900,154),lambda d,s,accent=accent:[
            d.line((450+side*(395+i*16),77-dy,450+side*(405+i*16),77-dy*1.25),fill=accent,width=3)
            for side in (-1,1) for i,dy in enumerate((-45,0,45))])
        (DEST/"Graphics"/directory/"Script.lua").write_text('''local elapsed = 0
function init()
    func:AddGraph("Banner.png")
    func:AddGraph("Rays.png")
end
function playEndAnime(player) elapsed = 0 end
function update(player) elapsed = elapsed + deltaTime end
function draw(player)
    local t = math.min(1, elapsed / 0.38)
    local scale = 0.96 + 0.04 * (1-(1-t)^3)
    func:SetOpacity(math.min(255, elapsed * 1600), "Banner.png")
    func:SetScale(scale, scale, "Banner.png")
    func:DrawGraphCenter(814, 256, "Banner.png")
    func:SetOpacity(math.max(0, 190 * (1-elapsed/1.2)), "Rays.png")
    func:SetScale(0.92 + math.min(elapsed,1.2)*0.15, 1, "Rays.png")
    func:DrawGraphCenter(814, 256, "Rays.png")
end
''',encoding="utf-8")


def judge_meter_artwork():
    def paint(draw,size):
        draw.rounded_rectangle((1,1,size[0]-2,size[1]-2),8,fill="#edf3f5",outline="#c7d8df",width=2)
        label(draw,(70,28),"叩けた率",16)
        for y,text,color in ((91,"良",RED),(143,"可",BLUE),(195,"不可",INK),(247,"連打",INK)):
            label(draw,(34,y),text,18,color)
    image("5_Game/Judge_Meter.png",(328,286),paint)


def training_artwork():
    image("5_Game/19_Training/Down.png", (1280,360), lambda d,s: d.rectangle((0,0,*s),fill=PAPER))
    image("5_Game/19_Training/Background_Up.png", (1280,180), lambda d,s: d.rectangle((0,0,*s),fill=PAPER))
    image("5_Game/19_Training/BigTaiko.png", (1,1), lambda d,s: None)
    for name,color in (("Red",RED),("White","#c6d9e1")):
        image(f"5_Game/19_Training/ProgressBar_{name}.png",(900,12),lambda d,s,c=color:d.rounded_rectangle((0,0,900,12),5,fill=c))
    image("5_Game/19_Training/GoGoRange.png",(8,3),lambda d,s:d.rectangle((0,0,*s),fill=GOLD),supersample=1)
    image("5_Game/19_Training/GoGoPoint.png",(14,16),lambda d,s:d.polygon(((0,16),(7,0),(14,16)),fill=GOLD))
    image("5_Game/19_Training/JumpPoint.png",(14,18),lambda d,s:d.polygon(((0,0),(14,0),(7,18)),fill=BLUE))
    image("5_Game/19_Training/Speed_Measure.png",(330,50),lambda d,s:[label(d,(35,28),"x",19),label(d,(108,28),".",19),label(d,(165,28),"小節",18),label(d,(272,28),"/",19)])
    image("5_Game/19_Training/BigNumber.png",(200,30),lambda d,s:[label(d,(i*20+10,15),str(i),25) for i in range(10)])
    image("5_Game/19_Training/SmallNumber.png",(170,23),lambda d,s:[label(d,(i*17+8,11),str(i),19) for i in range(10)])
    for source,target in (("1P_Frame.png","Tokkun_Frame.png"),("1P_Background.png","1P_Background_Tokkun.png")):
        original=DEST / "Graphics/5_Game/6_Taiko" / source
        if original.exists(): shutil.copyfile(original,original.with_name(target))


def main():
    DEST.mkdir(parents=True, exist_ok=True)
    # Pocket's own layout. No inherited skin positions or actor motion tables.
    config = dict(line.split("=",1) for line in f"""
Text_ForeColor=#193544
Text_BackColor=#EAF3F6
SongSelect_Bar_Count=9
SongSelect_Bar_X=120,120,120,120,120,120,120,120,120
SongSelect_Bar_Y=-130,-35,60,155,250,345,440,535,630
SongSelect_List_Wrap=0
SongSelect_Box_Animation=0
SongSelect_Bar_Anim_X=0,0,0,0,0,0,0,0,0
SongSelect_Bar_Anim_Y=0,0,0,0,0,0,0,0,0
SongSelect_Bar_Title_Offset=316,40
SongSelect_Bar_Box_Offset=316,40
SongSelect_Bar_BackBox_Offset=316,40
SongSelect_Bar_Random_Offset=316,40
SongSelect_Bar_SubTitle_Offset=316,78
SongSelect_MusicName_Scale=22
SongSelect_BoxName_Scale=23
SongSelect_Subtitle_Scale=14
SongSelect_BoxText_Scale=16
SongSelect_Title_MaxSize=570
SongSelect_SubTitle_MaxSize=570
SongSelect_VerticalText=0
SongSelect_Bar_Center_Move=0
SongSelect_Frame_Score_X=160,282,404,526
SongSelect_Frame_Score_Y=384,384,384,384
SongSelect_Level_Number_X=245,367,489,611
SongSelect_RegularCrowns_Offset_X=575,575
SongSelect_RegularCrowns_Offset_Y=110,110
SongSelect_RegularCrowns_ScoreRank_Offset_X=0,0
SongSelect_RegularCrowns_ScoreRank_Offset_Y=42,42
SongSelect_RegularCrowns_Difficulty_Cymbol_Offset_X=0,0
SongSelect_RegularCrowns_Difficulty_Cymbol_Offset_Y=0,0
SongSelect_FavoriteStatus_Offset=30,120
SongSelect_NamePlate_X=896
SongSelect_NamePlate_Y=620
SongSelect_ModIcons_X=900
SongSelect_ModIcons_Y=680
SongSelect_Auto_X=900
SongSelect_Auto_Y=680
SongSelect_Bpm_Show=0
SongSelect_Maker_Show=0
SongSelect_FloorNum_Show=0
SongSelect_Difficulty_Select_Title=640,140
SongSelect_Difficulty_Select_SubTitle=640,180
SongSelect_Difficulty_Back=640,290
SongSelect_Option_OptionType_Y=379
SongSelect_Option_Value_Y=379
SongSelect_Option_Interval=0,40.8
SongSelect_Difficulty_Bar_X=255,341,426,569,712,855,855
SongSelect_Difficulty_Bar_Y=270,270,270,270,270,270,270
SongSelect_Difficulty_Bar_Back_Rect=0,0,86,236
SongSelect_Difficulty_Bar_Option_Rect=86,0,85,236
SongSelect_Difficulty_Bar_Easy_Rect=171,0,138,236
SongSelect_Difficulty_Bar_Normal_Rect=314,0,138,236
SongSelect_Difficulty_Bar_Hard_Rect=457,0,138,236
SongSelect_Difficulty_Bar_Oni_Rect=600,0,138,236
SongSelect_Difficulty_Bar_Edit_Rect=743,0,138,236
SongSelect_Difficulty_Star_X=444,587,730,873,873
SongSelect_Difficulty_Star_Y=459,459,459,459,459
SongSelect_Difficulty_Star_Interval=12,0
SongSelect_Difficulty_Crown_1P_X=452,595,738,881,881
SongSelect_Difficulty_Crown_1P_Y=350,350,350,350,350
Game_ScrollField_X={JUDGE_ORIGIN[0]}
Game_ScrollField_Y={JUDGE_ORIGIN[1]}
Game_Notes_Interval=960
Game_Lane_X={JUDGE_ORIGIN[0]}
Game_Lane_Y={JUDGE_ORIGIN[1]}
Game_Lane_Sub_X=349
Game_Lane_Sub_Y={LANE_SUB_Y}
Game_Judge_X=369
Game_Judge_Y=142
Game_Judge_Move=0,13
Game_JudgeFrame_AddBlend=0
Game_Combo_Min=1
Game_Taiko_X=190
Game_Taiko_Y=207
Game_Taiko_NamePlate_X=40
Game_Taiko_NamePlate_Y=321
Game_Taiko_ModIcons_X=40
Game_Taiko_ModIcons_Y=410
Game_Score_X=320
Game_Score_Y=115
Game_Score_Interval=26
Game_Combo_X=240
Game_Combo_Y=240
Game_Combo_Interval=24
Game_Combo_Text_X=240
Game_Combo_Text_Y=276
Game_Gauge_X=492
Game_Gauge_Y=115
Game_Gauge_Rect=0,0,700,44
Game_Gauge_ClearText_X=1050
Game_Gauge_ClearText_Y=160
Game_Gauge_ClearText_Rect=0,44,58,24
Game_Gauge_ClearText_Clear_Rect=58,44,58,24
Gauge_Soul_X=1200
Gauge_Soul_Y=121
Gauge_Soul_Fire_X=1184
Gauge_Soul_Fire_Y=105
Game_Gauge_Rainbow_Timer=50
Game_MusicName_X=1230
Game_MusicName_Y=35
Game_MusicName_MaxWidth=760
Game_MusicName_FontSize=25
Game_Chara_X=28
Game_Chara_Y=0
Game_Chara_Resolution=100,100
Game_Chara_Balloon_X=28
Game_Chara_Balloon_Y=0
Game_PuchiChara_X=150
Game_PuchiChara_Y=84
Game_Effects_Hit_Explosion_X={JUDGE_CENTER[0]-96}
Game_Effects_Hit_Explosion_Y={JUDGE_CENTER[1]-96}
Game_Effect_HitExplosion_AddBlend=0
Game_Effect_HitExplosionBig_AddBlend=0
Game_Effect_NotesFlash=160,160,12
Game_Effect_NotesFlash_Timer=19
Game_Effect_FlyingNotes_StartPoint_X={JUDGE_CENTER[0]}
Game_Effect_FlyingNotes_StartPoint_Y={JUDGE_CENTER[1]}
Game_Effect_FlyingNotes_EndPoint_X=1216
Game_Effect_FlyingNotes_EndPoint_Y=137
Game_Effect_GoGoSplash=160,180,12
Game_Effect_GoGoSplash_X={JUDGE_CENTER[0]}
Game_Effect_GoGoSplash_Y=321
Game_Effect_GoGoSplash_Timer=20
Game_Effect_GoGoSplash_Rotate=0
Game_Effect_GoGoFire=160,160
Result_NamePlate_X=60
Result_NamePlate_Y=620
Result_ModIcons_X=64
Result_ModIcons_Y=680
Result_MusicName_X=640
Result_MusicName_Y=36
Result_MusicName_ReferencePoint=1
Result_MusicName_MaxWidth=1100
Result_MusicName_ForeColor=#FFFFFF
Result_MusicName_BackColor=#193544
Result_Number_Interval=25
Result_Score_Number_Interval=37
Result_Gauge_Rainbow_X=137
Result_Gauge_Rainbow_Y=160
Result_Gauge_ClearText_X=540
Result_Gauge_ClearText_Y=160
Result_Gauge_ClearText_Rect=0,35,42,20
Result_Gauge_ClearText_Clear_Rect=42,35,42,20
Result_Soul_Text_X=640
Result_Soul_Text_Y=160
Result_Soul_Fire_X=624
Result_Soul_Fire_Y=144
""".strip().splitlines())
    config.update(Name="Pocket Simple", Version="4", Creator="TJA Pocket",
                  Resolution=",".join(map(str,CANVAS)), TjaPocket_SkinFormat="opentaiko-0.5",
                  Game_Notes_Anime="0", Game_Notes_Size=f"{NOTE_CELL},{NOTE_CELL}",
                  SongSelect_Preimage_Size="0,0", SongSelect_RegularCrowns_Offset="30,30",
                  Result_MusicName_FontSize="25", Result_Gauge_Base_X="135", Result_Gauge_Base_Y="160",
                  Result_Gauge_X="137", Result_Gauge_Y="160", Result_Score_X="420", Result_Score_Y="280",
                  Result_Perfect_X="1060", Result_Perfect_Y="220", Result_Good_X="1060", Result_Good_Y="280",
                  Result_Miss_X="1060", Result_Miss_Y="340", Result_Roll_X="1060", Result_Roll_Y="400",
                  Result_MaxCombo_X="1060", Result_MaxCombo_Y="460")
    config.update(Result_ScoreRankEffect_X="420", Result_ScoreRankEffect_Y="450",
                  Result_CrownEffect_X="600", Result_CrownEffect_Y="450")
    config.update(SongSelect_Frame_Score_Y="384,384,384,384",
                  SongSelect_Level_Number_Interval="14,0",
                  SongSelect_Difficulty_Crown_1P_Y="350,350,350,350,350",
                  SongSelect_Difficulty_ScoreRank_1P_X="497,641,785,929,929",
                  SongSelect_Difficulty_ScoreRank_1P_Y="350,350,350,350,350",
                  SongSelect_Difficulty_Number_X="475,618,761,904,904",
                  SongSelect_Difficulty_Number_Y="410,410,410,410,410",
                  SongSelect_Difficulty_Number_Interval="18,0")
    config.update(Game_Balloon_Roll_Frame_X="220", Game_Balloon_Roll_Frame_Y="52",
                  Game_Balloon_Roll_Number_X="410", Game_Balloon_Roll_Number_Y="110",
                  Game_Balloon_Balloon_Frame_X="700", Game_Balloon_Balloon_Frame_Y="52",
                  Game_Balloon_Balloon_Number_X="890", Game_Balloon_Balloon_Number_Y="110",
                  Game_Kusudama_Number_X="640", Game_Kusudama_Number_Y="110",
                  Game_Balloon_Number_Size="24,32", Game_Balloon_Number_Interval="24,0",
                  Game_Balloon_Balloon_Number_Scale="1", Game_Balloon_Roll_Number_Scale="1")
    config["SongSelect_Bar_Select"] = "120,250"
    difficulty_x = (255,341,426,569,712,855,855)
    difficulty_widths = (86,85,138,138,138,138,138)
    config.update(SongSelect_Difficulty_Select_Bar_X=",".join(str(x+w/2-14) for x,w in zip(difficulty_x,difficulty_widths)),
                  SongSelect_Difficulty_Select_Bar_Y="244,244,244,244,244,244,244",
                  SongSelect_Difficulty_Select_Bar_Back_X="255,341,426,569,712,855,855",
                  SongSelect_Difficulty_Select_Bar_Back_Y="270,270,270,270,270,270,270",
                  SongSelect_Difficulty_Select_Bar_Cursor_Rect="0,0,28,16",
                  SongSelect_Difficulty_Select_Bar_Back1_Rect="0,0,0,0",
                  SongSelect_Difficulty_Select_Bar_Back2_Rect="0,0,0,0",
                  SongSelect_Difficulty_Select_Bar_Anime="0,0", SongSelect_Difficulty_Select_Bar_AnimeIn="0,0")
    config.update(Game_Score_X="280",Game_Score_Y="156",Game_Score_Size="26,34",Game_Score_Padding="26",
                  Game_Score_Add_X="280",Game_Score_Add_Y="185",Game_ScoreAddBonus_X="280",Game_ScoreAddBonus_Y="185",
                  Game_Taiko_Combo_X="240",Game_Taiko_Combo_Y="242",Game_Taiko_Combo_Ex_X="240",Game_Taiko_Combo_Ex_Y="242",
                  Game_Taiko_Combo_Ex4_X="240",Game_Taiko_Combo_Ex4_Y="242",Game_Taiko_Combo_Padding="24,24,22",
                  Game_Taiko_Combo_Size="40,48",Game_Taiko_Combo_Size_Ex="40,48",Game_Taiko_Combo_Scale="0.6,0.6,0.55",
                  Game_Taiko_Combo_Text_X="240",Game_Taiko_Combo_Text_Y="272",Game_PuchiChara_X="340",Game_PuchiChara_Y="105",
                  Game_Effect_Fire_X="334",Game_Effect_Fire_Y="176",Game_Effect_Fire_AddBlend="0",
                  Result_MusicName_ReferencePoint="0",Result_MusicName_MaxSize="1100",Text_MaxWidth="1040")
    config.update(Game_Balloon_Roll_Frame_X="780",Game_Balloon_Roll_Frame_Y="365",Game_Balloon_Roll_Number_X="970",Game_Balloon_Roll_Number_Y="421",
                  Game_Balloon_Balloon_Frame_X="780",Game_Balloon_Balloon_Frame_Y="365",Game_Balloon_Balloon_Number_X="970",Game_Balloon_Balloon_Number_Y="421",
                  Game_Kusudama_Number_X="900",Game_Kusudama_Number_Y="421")
    config.update(Game_Chara_Bounds="24,0,240,140",Game_PuchiChara_Scale="0.36,0.36",Game_PuchiChara_Sine="3",
                  Game_Judge_Y="330",
                  Game_Taiko_Background_X="0",Game_Taiko_Background_Y="191",
                  Game_PuchiChara_BalloonX="340",Game_PuchiChara_BalloonY="105",
                  # Each row is 64px tall (NamePlate.png is 240x768). Keep every
                  # text line inside its row: at the old 48px offset the 12px
                  # name was clipped by the row bottom on select/result/game.
                  NamePlate_Title_Offset="110,22",NamePlate_Dan_Offset="38,40",NamePlate_Name_Offset_Full="142,40",
                  NamePlate_Name_Offset_Normal="110,32",NamePlate_Name_Offset_WithTitle="110,38",
                  NamePlate_Name_Width_Normal="180",NamePlate_Font_Name_Size_Normal="15",
                  NamePlate_Font_Title_Size="10",NamePlate_Font_Dan_Size="11",NamePlate_Font_Name_Size_WithTitle="12")
    config.update(Game_Effect_NotesFlash="64,64,12",Game_Score_Add_Plus="1",Game_Judge_Overlap="0",
                  SongSelect_Bar_SubTitle_Offset="316,65",Result_Gauge_Rect="0,0,487,35",
                  SongLoading_Title_X="640",SongLoading_Title_Y="310",SongLoading_Title_MaxSize="1100",SongLoading_Title_FontSize="28",
                  SongLoading_SubTitle_X="640",SongLoading_SubTitle_Y="368",SongLoading_SubTitle_MaxSize="1100",SongLoading_SubTitle_FontSize="18",
                  SongLoading_Title_ForeColor=INK,SongLoading_Title_BackColor=PAPER,SongLoading_SubTitle_ForeColor=INK,SongLoading_SubTitle_BackColor=PAPER)
    config.update(SongSelect_Table_X="820",SongSelect_Table_Y="250",SongSelect_Bpm_Show="1",SongSelect_Info_Foreground="1",
                  SongSelect_Bpm_X="920,1030,1140",SongSelect_Bpm_Y="350,350,350",SongSelect_Bpm_Interval="18,0")
    config.update(Menu_Chara_Bounds="850,405,300,200",Result_Chara_Bounds="80,285,300,305",
                  Adjustments_MenuPuchichara_X="155",Adjustments_MenuPuchichara_Y="-25",
                  SongSelect_Difficulty_Table_Show="0",Text_OutlineScale="0",
                  Result_Soul_Text_X="640",Result_Soul_Text_Y="177",Result_Soul_Fire_X="640",Result_Soul_Fire_Y="177")
    lx, ly, lw, lh = SELECT_LIST
    dx, dy, dw, dh = SELECT_DETAIL
    card_width = 80
    card_x = [dx+16+i*86 for i in range(5)]
    config.update(SongSelect_List_Rect=",".join(map(str, SELECT_LIST)),
                  SongSelect_List_Detail_Rect=",".join(map(str, SELECT_DETAIL)),
                  SongSelect_Bar_Count=str(SELECT_ROWS),
                  SongSelect_Bar_X=",".join([str(lx)]*SELECT_ROWS),
                  SongSelect_Bar_Y=",".join(str(ly+i*lh//SELECT_ROWS) for i in range(SELECT_ROWS)),
                  SongSelect_Bar_Select=f"{lx},{ly}",SongSelect_MusicName_Scale="22",SongSelect_BoxName_Scale="17",
                  SongSelect_Scroll_Interval="0.035",SongSelect_Shorten_Frame_Fade="1",
                  SongSelect_Box_Opening_Interval="0.16",SongSelect_Difficulty_Transition_Speed="3",
                  Game_End_Hold_MS="1800",Game_End_Fade_MS="350",
                  SongSelect_Frame_Score_X=",".join(map(str,card_x)),
                  SongSelect_Frame_Score_Y=",".join([str(dy+220)]*5),
                  SongSelect_Level_Number_X=",".join(str(x+40) for x in card_x),
                  SongSelect_Level_Number_Y=",".join([str(dy+254)]*5),
                  SongSelect_Level_Number_Interval="14,0",
                  SongSelect_RegularCrowns_ScoreRank_Offset_X="0,42",
                  SongSelect_RegularCrowns_ScoreRank_Offset_Y="0,0",
                  # Same baseline as the result plate: at 660 the fixed 0.5.3
                  # name centre (y+44, 12pt) fell below the plate and the canvas.
                  # Keep the plate above the character's centre so the two line up.
                  SongSelect_NamePlate_X=str(dx),SongSelect_NamePlate_Y="620",
                  Adjustments_MenuPuchichara_X="-100",Adjustments_MenuPuchichara_Y="-100")
    for unused in ("Game_Chara_Resolution", "Game_Combo_X", "Game_Combo_Y", "Game_Combo_Interval", "Game_Combo_Text_X", "Game_Combo_Text_Y", "Game_Effect_GoGoFire"):
        config.pop(unused, None)
    # Explicit normal-1P gameplay contract from Nijiiro Style. Keep menu and
    # result layout independent, and do not inherit unrelated skin settings.
    config.update(Game_Judge_X="369",Game_Judge_Y="156",Game_Judge_Move="0,13",
                  Game_Score_X="25",Game_Score_Y="229",Game_Score_Padding="21",
                  Game_Score_Add_X="0",Game_Score_Add_Y="186",Game_ScoreAddBonus_X="55",Game_ScoreAddBonus_Y="318",
                  Game_Taiko_X="205",Game_Taiko_Y=str(JUDGE_CENTER[1]-60),Game_Taiko_Background_Y=str(JUDGE_ORIGIN[1]),
                  Game_Taiko_NamePlate_X="0",Game_Taiko_NamePlate_Y="321",
                  Game_Taiko_ModIcons_X="80",Game_Taiko_ModIcons_Y="236",
                  Game_Taiko_Combo_X="267",Game_Taiko_Combo_Y="267",
                  Game_Taiko_Combo_Ex_X="267",Game_Taiko_Combo_Ex_Y="273",
                  Game_Taiko_Combo_Ex4_X="265",Game_Taiko_Combo_Ex4_Y="273",
                  Game_Taiko_Combo_Padding="34,34,30",Game_Taiko_Combo_Scale="1,1,0.9",
                  Game_Taiko_Combo_Text_X="265",Game_Taiko_Combo_Text_Y="300",
                  Game_Gauge_Y="144",Game_Gauge_ClearText_X="1038",Game_Gauge_ClearText_Y="144",
                  Gauge_Soul_X="1184",Gauge_Soul_Y="125",Gauge_Soul_Fire_X="1112",Gauge_Soul_Fire_Y="52",
                  Game_PuchiChara_X="100",Game_PuchiChara_Y="140",Game_PuchiChara_Scale="0.6,0.8",
                  Game_PuchiChara_Sine="20",Game_PuchiChara_BalloonX="300",Game_PuchiChara_BalloonY="240",
                  Game_Balloon_Balloon_X="382",Game_Balloon_Balloon_Y="115",
                  Game_Balloon_Balloon_Frame_X="382",Game_Balloon_Balloon_Frame_Y="80",
                  Game_Balloon_Balloon_Number_X="423",Game_Balloon_Balloon_Number_Y="187",
                  Game_Balloon_Roll_Frame_X="218",Game_Balloon_Roll_Frame_Y="-3",
                  Game_Balloon_Roll_Number_X="313",Game_Balloon_Roll_Number_Y="122",
                  Game_Balloon_Number_Size="63,75",Game_Balloon_Number_Interval="55,0",
                  Game_Balloon_Balloon_Number_Scale="0.879",
                                    Game_Effect_FlyingNotes_EndPoint_X="1222",Game_Effect_FlyingNotes_EndPoint_Y="164",
                  Game_Effect_FlyingNotes_Sine="220",Game_Effect_FlyingNotes_Timer="4")
    config.update(Game_Gauge_ClearText_X="1009",Game_Gauge_ClearText_Y="116",
                  Gauge_Soul_X="1202",Gauge_Soul_Y="146",Gauge_Soul_Fire_X="1190",Gauge_Soul_Fire_Y="134",
                  Game_Gauge_Rainbow_Timer="60",Game_Effect_FlyingNotes_EndPoint_X="1222",Game_Effect_FlyingNotes_EndPoint_Y="166",
                  Result_Gauge_Base_X="137",Result_Gauge_Base_Y="160",Result_Gauge_ClearText_X="496",Result_Gauge_ClearText_Y="138",
                  Result_Soul_Text_X="656",Result_Soul_Text_Y="177",Result_Soul_Fire_X="656",Result_Soul_Fire_Y="177")
    config.update(Game_Chara_X="0",Game_Chara_Balloon_X="0",Result_NamePlate_X="4",Result_NamePlate_Y="648",
                  # Keep the menu/result characters inside their own band: the
                  # select detail card ends at y=438 and the difficulty bars
                  # start at x=255, so the character sits at 40..250, 444..620.
                  Menu_Chara_Bounds="40,440,210,180",Result_Chara_Bounds="104,330,220,230")
    # くすだまのキャラ（左上基準、320x184 を 0.96 倍 = 307.2x176.64。roll.rs visit_kusudama_actor、
    # CActImplCharacter.cs:511-528）は、レーンの右下・タッチ太鼓（中心 (640,686.67)、半径 289.67）の
    # 右上の隙間で待つ。矩形 950..1257.2 x 380..556.64: 画面内、レーンの帯（y<=333）から 47 下、
    # 太鼓の円から 46.5 離れる（x>=930 なら円と重ならない）。入りは (x0-640, y0-360) から弧を描き、
    # 割れると左上へ、割れないと真下へ抜ける（式は C# のまま）。
    config.update(Game_Chara_Kusudama_X="950",Game_Chara_Kusudama_Y="380")
    config.update(Game_Balloon_Roll_Number_X="298",
                  Game_Balloon_Roll_Number_Y="126",Game_Balloon_Balloon_Number_X="426",Game_Balloon_Balloon_Number_Y="204",
                  SongLoading_Transition="fade",
                  SongLoading_Plate_X="640",SongLoading_Plate_Y="350",SongLoading_Plate_ReferencePoint="Center",
                  SongLoading_Title_ReferencePoint="Center",SongLoading_SubTitle_ReferencePoint="Center",
                  SongLoading_Title_Y="322",SongLoading_SubTitle_Y="374",
                  SongLoading_Title_BackColor="#FFFFFF",SongLoading_SubTitle_BackColor="#FFFFFF")
    for key in ("Game_Chara_Bounds",):
        config.pop(key,None)
    senote_y = LANE_SUB_Y + LANE_SUB_HEIGHT/2 - JUDGE_ORIGIN[1] - SENOTE_SIZE[1]/2
    config.update(Game_SENote_Size="136,30",Game_SENotes_Offset_X="-3,-3",
                  Game_SENotes_Offset_Y=f"{senote_y:g},{senote_y:g}")
    # Crown/rank positions are top-left anchored in difficulty selection.
    for key, shift in (("SongSelect_Difficulty_Crown_1P_X",6), ("SongSelect_Difficulty_Crown_1P_Y",5),
                       ("SongSelect_Difficulty_ScoreRank_1P_X",5), ("SongSelect_Difficulty_ScoreRank_1P_Y",4)):
        config[key] = ",".join(str(float(v)-shift) for v in config[key].split(","))
    combo_balloon_artwork()
    # Center the visible digit + label block inside the bubble.
    # The skin opts into Game_Balloon_Combo_Number_Centered so the INI anchors
    # name the visual center of the digit strip; ink margins are measured from
    # the actual atlas rather than the atlas cell padding.
    combo_center = (220+270/2, 30+120/2)
    atlas = Image.open(DEST / "Graphics/5_Game/11_Balloon/Number_Combo.png")
    digit_boxes = [atlas.crop((i*40,0,(i+1)*40,48)).getbbox() for i in range(10)]
    digit_top, digit_bottom = min(b[1] for b in digit_boxes), max(b[3] for b in digit_boxes)
    label_box = atlas.crop((0,96,120,128)).getbbox()
    digit_height, label_height = digit_bottom-digit_top, label_box[3]-label_box[1]
    group_top = combo_center[1]-(digit_height+10+label_height)/2
    digit_y = group_top-digit_top
    label_x = round(combo_center[0]-(label_box[0]+label_box[2])/2)
    label_y = group_top+digit_height+10-label_box[1]
    config.update(Game_Balloon_Combo_X="220",Game_Balloon_Combo_Y="30",
                  Game_Balloon_Combo_Number_X=f"{combo_center[0]:g}",Game_Balloon_Combo_Number_Y=f"{digit_y:g}",
                  Game_Balloon_Combo_Number_Ex_X=f"{combo_center[0]:g}",Game_Balloon_Combo_Number_Ex_Y=f"{digit_y:g}",
                  Game_Balloon_Combo_Number_Size="40,48",Game_Balloon_Combo_Number_Interval="36,0",
                  Game_Balloon_Combo_Number_Centered="1",
                  Game_Balloon_Combo_Text_X=f"{label_x:g}",Game_Balloon_Combo_Text_Y=f"{label_y:g}",
                  Game_Balloon_Combo_Text_Ex_X=f"{label_x:g}",Game_Balloon_Combo_Text_Ex_Y=f"{label_y:g}",
                  Game_Balloon_Combo_Text_Rect="0,96,120,32")
    # The kusudama count is bottom-anchored, stepped by the cell width and scaled by
    # Game_Balloon_Balloon_Number_Scale (roll.rs visit_hud); centre it on the plate.
    number_scale = float(config["Game_Balloon_Balloon_Number_Scale"])
    config.update(Game_Kusudama_Number_X=str(round(KUSU_ORIGIN[0]+KUSU_NUMBER_CELL[0]*(1-number_scale)/2)),
                  Game_Kusudama_Number_Y=str(round(KUSU_BALL_Y+KUSU_NUMBER_CELL[1]*number_scale/2)))
    config.update(JUDGE_METER_CONFIG)
    config.update(DAN_CONFIG)
    (DEST / "SkinConfig.ini").write_text("\n".join(f"{k}={v}" for k,v in config.items())+"\n", encoding="utf-8")
    (DEST / "TjaPocketSkin.ini").write_text("id=pocket-simple\nname=Pocket Simple\ninstallDirectory=skins/pocket-simple\ndefault=true\n", encoding="utf-8")
    (DEST / "TjaPocketConfig.ini").write_text("[TjaPocket]\nfont_locale=ja\nfont_main=Fonts/NotoSansJP-Medium.ttf\nfont_box=Fonts/NotoSansJP-Medium.ttf\ntouch_drum_visible=1\n", encoding="utf-8")
    (DEST / "TjaPocketGameplay.ini").write_text(f"""[Gameplay]
resolution_x={CANVAS[0]}
resolution_y={CANVAS[1]}
// Rasterize at the skin's own canvas. A 1920x1080 raster costs 2.25x the fill and
// texture upload per frame, which made gameplay heavier than HEAD. Raise this
// only with a measured frame-time budget.
render_width={CANVAS[0]}
render_height={CANVAS[1]}
lane_y={JUDGE_ORIGIN[1]}
note_y={JUDGE_ORIGIN[1]}
judge_x={JUDGE_ORIGIN[0]}
judge_frame_x={JUDGE_CENTER[0]}
judge_frame_y={JUDGE_CENTER[1]}
px_per_beat=240
note_radius={NOTE_CELL//2}
big_note_radius={NOTE_CELL//2}
background_color=#EAF3F6
lane_color=#253D49
note_color_don=#E94E40
note_color_kat=#2396BD
bar_color=#748994
drum_cx=640
drum_cy=686.6667
drum_radius=289.6667
drum_face_color=#FFFFFF
drum_rim_color=#193544
drum_flash_frames=6
[TjaPocket]
show_adlib=false
""", encoding="utf-8")
    (DEST / "Fonts").mkdir(exist_ok=True)
    font_dest = DEST / "Fonts" / FONT.name
    if FONT.resolve() != font_dest.resolve():
        shutil.copyfile(FONT, font_dest)
    licenses = REFERENCE / "Fonts/Licenses"
    if licenses.is_dir():
        for license in licenses.rglob("*"):
            if license.is_file() and "noto" in license.name.lower():
                shutil.copyfile(license, DEST / "Fonts" / license.name)

    for path in ("3_SongSelect/Background.png", "6_Result/Background.png"):
        image(path, (1280,720), lambda d,s: d.rectangle((0,0,1280,8), fill=RED), PAPER)
    loading_artwork()
    nameplate_artwork()
    def list_background(draw,size):
        draw.rectangle((0,0,1280,5),fill=RED)
        label(draw,(130,57),"曲をえらぶ",30)
        draw.line((40,90,1240,90),fill="#CDDEE5",width=1)
    image("3_SongSelect/List_Background.png",CANVAS,list_background,PAPER)
    image("3_SongSelect/Song_Panel/Song_Panel_Song.png",CANVAS,
          lambda d,s: d.rounded_rectangle((dx,dy,dx+dw,dy+dh),16,fill="white"))
    def row(draw,size,selected=False,offset=0):
        draw.rounded_rectangle((0,offset,lw-1,offset+SELECT_ROW_HEIGHT-1),12,
                               fill="#DFEFF5" if selected else "white")
        if selected:
            draw.rounded_rectangle((0,offset,lw-1,offset+SELECT_ROW_HEIGHT-1),12,outline=BLUE,width=2)
            draw.rounded_rectangle((0,offset+12,4,offset+SELECT_ROW_HEIGHT-13),2,fill=BLUE)
    for path in ("3_SongSelect/Bar_Genre/Bar_Genre_0.png", "3_SongSelect/Bar_Genre_Back.png", "3_SongSelect/Bar_Genre_Random.png"):
        image(path,(lw,SELECT_ROW_HEIGHT),row)
    image("3_SongSelect/Bar_Select.png",(lw,SELECT_ROW_HEIGHT*2),
          lambda d,s: [row(d,s,True,offset) for offset in (0,SELECT_ROW_HEIGHT)])
    def icons(draw,size):
        draw.rounded_rectangle((37,7,48,14),2,fill=BLUE)
        draw.rounded_rectangle((35,11,61,27),3,fill=BLUE)
        draw.line((88,7,78,16,88,25),fill=INK,width=3)
        draw.line((79,16,93,16),fill=INK,width=3)
        draw.line((101,9,107,9,117,23,123,23),fill=INK,width=2)
        draw.line((101,23,107,23,117,9,123,9),fill=INK,width=2)
        draw.line((119,5,123,9,119,13),fill=INK,width=2)
        draw.line((119,19,123,23,119,27),fill=INK,width=2)
    image("3_SongSelect/List_Icons.png",(128,32),icons)
    dan_select_badge()
    dan_select_artwork()
    dan_result_artwork()
    dan_gameplay_artwork()
    character_artwork()  # 11_Characters/0 frames + CharaConfig.txt; verified byte-identical to the committed set
    for index in range(6): image(f"3_SongSelect/Table/{index}.png",(1,1),lambda d,s: None)
    digits("3_SongSelect/Bpm_Number.png",(22,32),columns=10)
    generate_notes()
    def roll_rainbow(draw,size):
        w,h=size
        for i in range(7):
            color = tuple(round(v*255) for v in colorsys.hsv_to_rgb(i/7,.55,1.0))
            inset = 8+i*3
            draw.arc((inset,inset+10,w-inset,h-inset),200,340,fill=(*color,190),width=3)
    image("5_Game/10_Effects/Rainbow.png",(128,96),roll_rainbow)
    def fireworks(draw,size):
        # 30 frames of 180x180: expanding gold burst, matching Explosion.png.
        for frame in range(30):
            age = frame/29
            cx = frame*180+90
            radius = 8+74*age
            alpha = round(230*(1-age)**1.4)
            for spoke in range(12):
                angle = spoke*math.tau/12+age*0.6
                inner = radius*0.35
                x0,y0 = cx+math.cos(angle)*inner, 90+math.sin(angle)*inner
                x1,y1 = cx+math.cos(angle)*radius, 90+math.sin(angle)*radius
                draw.line((x0,y0,x1,y1),fill=(230,184,61,alpha),width=max(1,round(3*(1-age))))
            draw.ellipse((cx-4,86,cx+4,94),fill=(255,246,200,alpha))
    image("5_Game/10_Effects/Hit/FireWorks.png",(180*30,180),fireworks)
    image("5_Game/Kusu.png", (260,130), kusudama_note)
    image("5_Game/FuseRoll.png", (390,130), lambda d,s: roll_strip(d,0,44,"#d98139"))
    def mine(draw,size):
        draw.ellipse((18,18,112,112),fill=INK)
        draw.line((45,45,85,85),fill="white",width=8)
        draw.line((85,45,45,85),fill="white",width=8)
    image("5_Game/Mine.png",(130,130),mine)
    def swap(draw,size):
        draw.ellipse((7,7,123,123),fill="#9465b7",outline=INK,width=4)
        label(draw,(65,65),"両",36,"white")
    image("5_Game/Swap.png",(130,130),swap)
    image("5_Game/Adlib.png",(130,130),lambda d,s: label(d,(65,65),"♪",68,BLUE))
    def roll_hud(draw,size):
        for index in range(5):
            x=index*240
            draw.rounded_rectangle((x+2,2,x+237,69),10,fill="white",outline=INK,width=2)
            label(draw,(x+56,36),"連打",24)
    image("5_Game/11_Balloon/Roll.png",(1200,72),roll_hud)
    image("5_Game/11_Balloon/Balloon.png",(240,72),lambda d,s: (panel(d,s),label(d,(56,36),"残り",24)))
    # Number_Roll and Kusudama_Number come from balloon_artwork(), which runs later.
    image("5_Game/11_Balloon/Fuseroll/Fuse.png",(240,72),lambda d,s: (panel(d,s),label(d,(56,36),"残り",24,"#d98139")))
    digits("5_Game/11_Balloon/Fuseroll/Number_Fuse.png",(24,32),columns=10,fill="#d98139")
    image("5_Game/Bar.png", (2,130), lambda d,s: None, "#748994")
    for name, color in (("Background_Main.png", "#253d49"),("Background_GoGo.png", "#694139"),("Background_Sub.png", "#d0e1e8")):
        image("5_Game/12_Lane/"+name,(931,130 if "Sub" not in name else LANE_SUB_HEIGHT),lambda d,s: None,color)
    for route,word,color in (("Normal","普通","#253d49"),("Expert","玄人","#315b53"),("Master","達人","#613f65")):
        image(f"5_Game/12_Lane/Base_{route}.png",(931,130),lambda d,s: None,color)
        image(f"5_Game/12_Lane/Text_{route}.png",(931,130),
              lambda d,s,word=word: label(d,(864,22),word,22,"#dce9ef"))
    lane_flashes()
    def judge(draw,size):
        for row, word in enumerate(("良","可","不可","連打")):
            label(draw,(45,row*60+30),word,42,GOLD if row==0 else "#FFF5E5",2)
    image("5_Game/Judge.png",(90,240),judge)
    def drum(draw,size):
        draw.ellipse((3,3,116,116),fill="#fff8df",outline=INK,width=4)
    image("5_Game/6_Taiko/Base.png",(120,120),drum)
    # No 1P_Frame: 0.5.3's Taiko_Frame is a 951x224 lane-wide sheet drawn at
    # (329,136) (CAct演奏Drumsレーン太鼓.cs:643-649), not a small ring around the
    # drum. pocket-simple keeps the Base/Don/Ka drum without that overlay.
    image("5_Game/6_Taiko/1P_Background.png",(JUDGE_ORIGIN[0],LANE_SUB_Y+LANE_SUB_HEIGHT-JUDGE_ORIGIN[1]),lambda d,s:None,"#CEDFE9")
    image("5_Game/6_Taiko/Don.png",(120,120),lambda d,s: d.ellipse((19,19,100,100),fill=RED))
    image("5_Game/6_Taiko/Ka.png",(120,120),lambda d,s: d.ellipse((5,5,114,114),outline=BLUE,width=12))
    digits("5_Game/6_Taiko/Score.png",(26,34),fill="white",stroke=1)
    digits("5_Game/6_Taiko/Score_1P.png",(26,34),columns=11,fill="white",stroke=1)
    for name in ("Combo.png", "Combo_Big.png"):
        digits("5_Game/6_Taiko/"+name,(40,48),columns=10,fill="white",stroke=2)
    # Combo_Midium/Huge are intentionally omitted: pocket-simple's contract is
    # Combo for 1-2 digits and Combo_Big for 3+ (pocket_simple.rs asserts it).
    def combo_effect(draw,size):
        for radius,alpha,width in ((22,90,2),(15,150,3),(7,230,4)):
            draw.ellipse((24-radius,24-radius,24+radius,24+radius),
                         outline=(255,243,190,alpha),width=width)
    image("5_Game/6_Taiko/Combo_Effect.png",(48,48),combo_effect)
    def auto_icon(draw,size):
        draw.rounded_rectangle((21,4,56,36),8,fill="#277790")
        label(draw,(38,20),"AUTO",9,"white")
    image("5_Game/21_ModIcons/Auto.png",(78,40),auto_icon)
    def gauge_flash(draw,size):
        # CAct演奏Drumsゲージ.cs:273-281 fades this over the 80-100% gauge.
        for y in range(size[1]):
            alpha = round(70 * math.sin(math.pi * y / max(1, size[1]-1)))
            draw.line((0,y,size[0]-1,y),fill=(255,246,200,alpha))
    image("5_Game/7_Gauge/Flash.png",(700,44),gauge_flash)
    image("5_Game/6_Taiko/Combo_Text.png",(100,24),lambda d,s: label(d,(50,12),"コンボ",18,"white",1))
    image("6_Result/Number.png", (352, 76), lambda draw, size: paint_result_number(draw, size, label))
    # Score_Number has exactly ten columns, unlike the count sheet.
    image("6_Result/Score_Number.png",(510,60),lambda d,s: [label(d,(i*51+25,30),str(i),46) for i in range(10)])
    def result_panel(draw,size):
        draw.rounded_rectangle((80,120,1200,590),18,fill="white",outline=INK,width=3)
        label(draw,(300,250),"スコア",26)
        for index,text in enumerate(("良","可","不可","連打数","最大コンボ")):
            label(draw,(835,240+index*60),text,23)
    image("6_Result/Panel.png",(1280,720),result_panel)
    def result_crowns(draw,size):
        for row in range(4):
            for state in range(3):
                crown_mark(draw,(state*120+60,row*60+30),(78,47),state,row%2)
    def result_ranks(draw,size):
        for row in range(4):
            for rank in range(7):
                rank_mark(draw,(rank*120+60,row*60+30),52,rank,row%2)
    badge_image("6_Result/CrownEffect.png",(360,240),result_crowns)
    badge_image("6_Result/ScoreRankEffect.png",(840,240),result_ranks)
    def select_crowns(draw,size):
        for i in range(15):
            x=i*43.2
            crown_mark(draw,(x+21.6,19.5),(36,28),i%3)
    badge_image("3_SongSelect/SongSelect_Crown.png",(648,39),select_crowns)
    badge_image("3_SongSelect/ScoreRank.png",(50,294),lambda d,s: [rank_mark(d,(25,i*42+21),36,i) for i in range(7)])
    def course_cards(draw,size):
        for i,(text,color) in enumerate(COURSES):
            x=i*card_width
            draw.rounded_rectangle((x+1,1,x+card_width-2,73),8,fill=PAPER)
            draw.rounded_rectangle((x+1,1,x+card_width-2,26),6,fill=color)
            label(draw,(x+card_width/2,14),text,12,"white")
            label(draw,(x+22,48),"★",14,color)
    image("3_SongSelect/Frame_Score.png",(card_width*5,75),course_cards)
    digits("3_SongSelect/Level_Number.png",(18,28),columns=10)
    def courses(draw,size):
        for x,width,text in ((0,86,"戻る"),(86,85,"設定")):
            draw.rounded_rectangle((x+2,2,x+width-3,234),10,fill="#cadce4",outline=INK,width=2)
            label(draw,(x+width/2,120),text,20)
        for i,(text,color) in enumerate(COURSES):
            x=171+i*143
            draw.rounded_rectangle((x+2,2,x+135,234),12,fill=color,outline=INK,width=3)
            label(draw,(x+69,44),text,20,"white")
    image("3_SongSelect/Difficulty_Select/Difficulty_Bar.png",(881,237),courses)
    def cursor(draw,size):
        draw.polygon(((0,0),(27,0),(13.5,14)),fill=RED)
    image("3_SongSelect/Difficulty_Select/Difficulty_Select_Bar.png",(28,17),cursor)
    image("3_SongSelect/Difficulty_Select/Difficulty_Back/Difficulty_Back_0.png",(1,1),lambda d,s: None)
    badge_image("3_SongSelect/Difficulty_Select/Difficulty_Crown.png",(160,32),
          lambda d,s: [crown_mark(d,((i+1)*40+20,16),(34,26),i) for i in range(3)])
    # 12x17 のセルに 15pt の★は横にはみ出す。12pt がセル幅ちょうど。
    image("3_SongSelect/Difficulty_Select/Difficulty_Star.png",(12,17),lambda d,s: label(d,(6,8.5),"★",12,"#d38816"))
    image("3_SongSelect/Difficulty_Select/Difficulty_Number.png",(220,32),lambda d,s: [label(d,(i*22+11,16),str(i),27) for i in range(10)])
    senote_artwork()
    effects()
    gauge_artwork()
    play_options_artwork()
    balloon_artwork()
    training_artwork()
    judge_meter_artwork()
    # Character artwork is a local design fixture, excluded from distribution.
    runpy.run_path(str(ROOT / "scripts/generate-pocket-sounds.py"))["generate"](DEST / "Sounds")
    # Retire known output of earlier generator revisions only.
    for old in (DEST / "Sounds/dong.wav", DEST / "Sounds/ka.wav", DEST / "Sounds/Taiko/don.wav", DEST / "Graphics/5_Game/7_Gauge/1P_Clear.png",
                DEST / "Fonts/MPLUSRounded1c-Medium.ttf", DEST / "Fonts/MPlusRounded1c.txt",
                DEST / "Graphics/7_DanResult/Pocket_Background.png", DEST / "Graphics/7_DanResult/Pocket_Status.png",
                DEST / "Graphics/5_Game/17_DanC/Pocket_Base.png"):
        if old.is_file():
            old.unlink()
    # Design-made effect art (scripts/pocket_simple_assets) replaces the
    # procedural placeholders above. Copied, not redrawn, so it stays byte
    # reproducible from the repository.
    design_assets = {
        "5_Game/10_Effects/Hit/FireWorks.png": "FireWorks.png",
        "5_Game/10_Effects/Rainbow.png": "Rainbow.png",
        "5_Game/6_Taiko/Combo_Effect.png": "Combo_Effect.png",
        "5_Game/7_Gauge/Flash.png": "Flash.png",
        "5_Game/21_ModIcons/Auto.png": "Auto.png",
        "5_Game/7_Gauge/Killzone.png": "Killzone.png",
        "5_Game/7_Gauge/Norma_Base.png": "Norma_Base.png",
        "5_Game/10_Effects/Hit/Bomb.png": "Bomb.png",
    }
    for relative, source in design_assets.items():
        target = DEST / "Graphics" / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / "scripts/pocket_simple_assets" / source, target)
    print(f"Generated {sum(1 for p in DEST.rglob('*') if p.is_file())} files, {sum(p.stat().st_size for p in DEST.rglob('*') if p.is_file())} bytes")


if __name__ == "__main__":
    main()
