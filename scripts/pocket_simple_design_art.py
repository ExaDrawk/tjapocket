# Pocket Simple の段位用アトラス。素材はすべて自作。

from PIL import ImageColor

INK = "#193544"
PAPER = "#eaf3f6"
DAN_LINE = "#adc8d4"
DAN_WASH = "#e2eff4"
WHITE = "#ffffff"
DAN_ORDER = ("#277790", "#497851", "#9d4e63")
DAN_ORDINALS = ("1st", "2nd", "3rd")


def paint_failed(draw, size, label):
    w, h = size
    # mm の字面は中心より下に出る。字面を中央に戻し、縁以外は透明にする。
    label(draw, (w / 2, h / 2 - 2.5), "達成失敗", 40, WHITE, 2)


def paint_exam_range(draw, size, label):
    w, h = size[0], size[1] // 2
    for row, word in enumerate(("以上", "未満")):
        top = row * h
        label(draw, (w / 2, top + h / 2 - 1.5), word, 24, INK, 0.5)


def paint_ordinal(draw, label, row, center, radii, rim, points, compact=False):
    cx, cy = center
    rx, ry = radii
    bounds = (cx - rx, cy - ry, cx + rx, cy + ry)
    if compact:
        draw.rectangle(bounds, fill=WHITE, outline=DAN_ORDER[row], width=rim)
    else:
        draw.ellipse(bounds, fill=WHITE, outline=DAN_ORDER[row], width=rim)
    # 小さい枠でも色だけに頼らず、文字の黒みとカウンターを両立させる。
    label(draw, (cx, cy - 1), DAN_ORDINALS[row], points, INK, 0.5)


def paint_exam_cymbol(draw, size, label):
    h = size[1] // 3
    for row, points in enumerate((20, 17, 20)):
        paint_ordinal(draw, label, row, (22, (row + 0.5) * h), (19, 19), 2, points)


def paint_small_exam_cymbol(draw, size, label):
    w, h = size[0], size[1] // 2
    for row, points in enumerate((14, 13)):
        paint_ordinal(draw, label, row, (w / 2, (row + 0.5) * h), (w / 2 - 1, h / 2 - 1.5),
                      1, points, compact=True)


def paint_song_panel_main(draw, size, label):
    w, h = size[0], size[1] // 3
    # label() の中央アンカーで、旧 label_left() と同じ描画原点に置く。
    headings = (("良", 9), ("可", 7.5), ("不可", 7.5), ("連打数", 9))
    for row in range(3):
        top = row * h
        draw.rectangle((1, top + 1, w - 2, top + h - 2), fill=WHITE, outline=DAN_LINE, width=1)
        draw.rectangle((22, top + 101, w - 22, top + 147), fill=DAN_WASH)
        paint_ordinal(draw, label, row, (57, top + 54), (22, 22), 2, (22, 20, 22)[row])
        for index, (word, y_shift) in enumerate(headings):
            x = 91 + index * 211
            label(draw, (x + 5 + 10.5 * len(word), top + 112 + y_shift), word, 21, INK)
        # The engine right-aligns each four-cell count at 200 + 211*j, so a
        # count ends 4 px before the next heading. A divider in the band keeps
        # "320 可" from reading as one group.
        for boundary in (1, 2, 3):
            x = 84 + boundary * 211
            draw.line((x, top + 104, x, top + 145), fill=DAN_LINE, width=1)


def paint_result_number(draw, size, label):
    w, h = size[0] // 11, size[1] // 2
    for row in range(2):
        for col, word in enumerate("0123456789%"):
            # セル幅は32pxでも、段位結果では22px送り。太さと字間をそこで決める。
            points = 33 if word == "%" else 37
            label(draw, ((col + 0.5) * w, (row + 0.5) * h - 2.5), word, points, INK, 1)


def paint_nameplate(draw, size):
    w, h = size[0], size[1] // 12
    # 0.5.3 の固定中心は称号 (124,22)、段位 (69,44)、名前 (144,44)。
    # 名前のビットマップ下端は行の 60.5px まで来るので、行は 64px
    # (240x768) にして板を最後まで描く。上段は称号の黒文字用に明るく、
    # 下段は白文字の名前用に INK。黒い縁取りは下段に溶けて字が読める。
    # Title ink sits at 10..24, the name/dan ink starts at 29 in every state
    # (title yes/no, dan yes/no), so 27 separates them without a straddle.
    split, radius = 27, 8
    step = 1 / draw.factor

    def box(row, left, top, right, bottom):
        return left, row * h + top, right, row * h + bottom

    draw.rounded_rectangle(box(3, 1, 1, w - 2, h - 2), radius=radius, fill=PAPER)
    draw.rounded_rectangle(box(3, 2, split, w - 3, h - 2), radius=radius, fill=INK)
    draw.rectangle(box(3, 2, split, w - 3, split + radius), fill=INK)
    draw.rounded_rectangle(box(3, 1, 1, w - 2, h - 2), radius=radius, outline=INK, width=2)

    # 段位の色は従来どおり板の上に重ねる。行 3 の板は上で描き終えた。
    shades = tuple(zip((8, 9, 10, 11), map(ImageColor.getrgb,
                       ("#dcebf2", "#dfede4", "#eae3ed", "#f3e9cf"))))
    for sample in range(0, round(split * draw.factor)):
        y = sample * step
        center = y + step / 2
        fade = min(1.0, (h - 1 - center) / 14)
        # A hint of the dan grade colour only: the plate's lower band must stay
        # dark enough for the white name and its black edge.
        alpha = round(70 * fade * fade * (3 - 2 * fade))
        for row, tint in shades:
            draw.rectangle(box(row, 3, y, w - 4, y), fill=(*tint, alpha))
