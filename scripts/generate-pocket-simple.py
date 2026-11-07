"""Generate Pocket Simple's original flat artwork; never edits reference skins.

Requires Pillow. Geometry follows the existing 720p renderer contract. All
pixels are drawn here; the bundled OFL font supplies Japanese glyphs.
"""
from pathlib import Path
import math
import colorsys
import shutil
import runpy
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "app/src/main/assets/skins/pocket-simple"
REFERENCE = ROOT / "app/src/main/assets/skins/jpn-nijiiro"
INK = "#193544"
RED = "#e94e40"
BLUE = "#2396bd"
PAPER = "#eaf3f6"
COURSES = (("かんたん", "#dc6949"), ("ふつう", "#6c9d4c"),
           ("むずかしい", "#398caf"), ("おに", "#ad508e"), ("裏", "#8460aa"))
FONT = REFERENCE / "Fonts/NotoSansJP-Medium.ttf"
GOLD = "#e6b83d"
CANVAS = (1280, 720)
JUDGE_METER_CONFIG = dict(Game_Judge_Meter="8,418",Game_Judge_Meter_Perfect="115,493",
    Game_Judge_Meter_Good="115,545",Game_Judge_Meter_Miss="115,597",Game_Judge_Meter_Roll="115,649",
    Game_Judge_Meter_HitRate="197,430",Game_Judge_Meter_PerfectRate="197,493",
    Game_Judge_Meter_GoodRate="197,545",Game_Judge_Meter_MissRate="197,597")
NOTE_CELL = 130
JUDGE_CENTER = (414, 256)
JUDGE_ORIGIN = tuple(v-NOTE_CELL//2 for v in JUDGE_CENTER)
LANE_SUB_Y = JUDGE_ORIGIN[1] + NOTE_CELL
LANE_SUB_HEIGHT = 28
SENOTE_SIZE = (136,30)
SELECT_LIST = (536, 128, 704, 504)
SELECT_DETAIL = (40, 128, 464, 352)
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
    result.save(target, optimize=True)


def badge_image(path, size, paint):
    # Area coverage avoids ringing outside tiny transparent badge edges.
    image(path,size,paint,supersample=8,resample=Image.Resampling.BOX)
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


def panel(draw, size):
    w, h = size
    draw.rounded_rectangle((2, 2, w-3, h-3), radius=16, fill="white", outline=INK, width=3)


def nameplate_artwork():
    def base(draw,size):
        # Row 3 is always visible; row 7 is only the optional dan background.
        draw.rounded_rectangle((1,3*54+1,218,3*54+52),8,fill="white",outline=INK,width=2)
    image("NamePlate.png",(220,648),base)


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
    image("5_Game/7_Gauge/Clear.png",(700,68),lambda d,s: (
        label(d,(29,56),"クリア",12,"#8EA5B1"),label(d,(87,56),"クリア",12,INK)))
    image("5_Game/7_Gauge/Soul.png",(40,80),lambda d,s: [soul_mark(d,(20,20+row*40),row==0) for row in range(2)],supersample=4)
    image("5_Game/7_Gauge/Fire.png",(64*8,64),gauge_halo,supersample=4)
    for name,mode in (("Gauge_Base.png","base"),("Gauge_Clear_Base.png","clear_base"),("Gauge_Clear.png","clear"),("Gauge_Frame.png","line")):
        image("6_Result/"+name,RESULT_GAUGE,lambda d,s,mode=mode:gauge_track(d,s,mode),supersample=4,resample=Image.Resampling.BOX)
    def result_fill(d,s):
        gauge_track(d,RESULT_GAUGE,"normal")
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
    digits("5_Game/11_Balloon/Number_Roll.png",(63,75),columns=10,fill=INK)
    digits("5_Game/11_Balloon/Kusudama/Kusudama_Number.png",(63,75),columns=10,fill=INK)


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
    target=ROOT/"design/app-icon-homage-20261017/drum-face-v4.svg"
    target.parent.mkdir(parents=True,exist_ok=True)
    ET.indent(svg)
    target.write_text(ET.tostring(svg,encoding="unicode")+"\n",encoding="utf-8")


def generate_notes():
    def notes(draw, size):
        # Concentric rings share the exact cell centre used by notes and flight.
        # Nijiiro's separate large/small target circles: 108px and 70px.
        # The inner ring matches the normal chip's contour at the same centre.
        draw.ellipse((10,11,118,119),outline="#8BA1AD",width=3)
        draw.ellipse((29,30,99,100),outline="#FFFFFF",width=3)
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
    for name, rgb in (("Red", (239,90,68)), ("Blue", (64,170,220)), ("Yellow", (255,224,124))):
        def paint(draw, size, rgb=rgb):
            for x in range(size[0]):
                alpha = round(96 * (1-x/(size[0]-1))**2)
                draw.line((x,0,x,size[1]-1),fill=(*rgb,alpha))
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
        for suffix, radius in (("",36),("_Big",54)):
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
SongSelect_MusicName_Scale=23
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
SongSelect_Difficulty_Select_Title=640,128
SongSelect_Difficulty_Select_SubTitle=640,176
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
SongSelect_Difficulty_Star_Interval=10,0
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
Game_Taiko_NamePlate_Y=350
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
Result_MusicName_ForeColor=#193544
Result_MusicName_BackColor=#EAF3F6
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
                  Result_MusicName_ReferencePoint="0",Result_MusicName_MaxSize="1100",Text_MaxWidth="1100")
    config.update(Game_Balloon_Roll_Frame_X="780",Game_Balloon_Roll_Frame_Y="365",Game_Balloon_Roll_Number_X="970",Game_Balloon_Roll_Number_Y="421",
                  Game_Balloon_Balloon_Frame_X="780",Game_Balloon_Balloon_Frame_Y="365",Game_Balloon_Balloon_Number_X="970",Game_Balloon_Balloon_Number_Y="421",
                  Game_Kusudama_Number_X="900",Game_Kusudama_Number_Y="421")
    config.update(Game_Chara_Bounds="24,0,240,140",Game_PuchiChara_Scale="0.36,0.36",Game_PuchiChara_Sine="3",
                  Game_Judge_Y="330",
                  Game_Taiko_Background_X="0",Game_Taiko_Background_Y="191",
                  Game_PuchiChara_BalloonX="340",Game_PuchiChara_BalloonY="105",
                  NamePlate_Title_Offset="110,25",NamePlate_Dan_Offset="38,48",NamePlate_Name_Offset_Full="142,48",
                  NamePlate_Name_Offset_Normal="110,36",NamePlate_Name_Offset_WithTitle="110,48",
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
                  SongSelect_Bar_Select=f"{lx},{ly}",SongSelect_MusicName_Scale="17",SongSelect_BoxName_Scale="17",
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
                  SongSelect_NamePlate_X=str(dx+64),SongSelect_NamePlate_Y="660",
                  Adjustments_MenuPuchichara_X="-100",Adjustments_MenuPuchichara_Y="-100")
    for unused in ("Game_Chara_Resolution", "Game_Combo_X", "Game_Combo_Y", "Game_Combo_Interval", "Game_Combo_Text_X", "Game_Combo_Text_Y", "Game_Effect_GoGoFire"):
        config.pop(unused, None)
    # Explicit normal-1P gameplay contract from Nijiiro Style. Keep menu and
    # result layout independent, and do not inherit unrelated skin settings.
    config.update(Game_Judge_X="369",Game_Judge_Y="156",Game_Judge_Move="0,13",
                  Game_Score_X="25",Game_Score_Y="229",Game_Score_Padding="21",
                  Game_Score_Add_X="27",Game_Score_Add_Y="187",Game_ScoreAddBonus_X="55",Game_ScoreAddBonus_Y="318",
                  Game_Taiko_X="205",Game_Taiko_Y=str(JUDGE_CENTER[1]-60),Game_Taiko_Background_Y=str(JUDGE_ORIGIN[1]),
                  Game_Taiko_NamePlate_X="-5",Game_Taiko_NamePlate_Y="297",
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
                  Game_Balloon_Balloon_Number_Scale="0.879",Game_Kusudama_Number_X="640",Game_Kusudama_Number_Y="353",
                  Game_Effect_FlyingNotes_StartPoint_X="414",Game_Effect_FlyingNotes_StartPoint_Y="260",
                  Game_Effect_FlyingNotes_EndPoint_X="1222",Game_Effect_FlyingNotes_EndPoint_Y="164",
                  Game_Effect_FlyingNotes_Sine="220",Game_Effect_FlyingNotes_Timer="4")
    config.update(Game_Gauge_ClearText_X="1009",Game_Gauge_ClearText_Y="116",
                  Gauge_Soul_X="1202",Gauge_Soul_Y="146",Gauge_Soul_Fire_X="1190",Gauge_Soul_Fire_Y="134",
                  Game_Gauge_Rainbow_Timer="60",Game_Effect_FlyingNotes_EndPoint_X="1222",Game_Effect_FlyingNotes_EndPoint_Y="166",
                  Result_Gauge_Base_X="137",Result_Gauge_Base_Y="160",Result_Gauge_ClearText_X="496",Result_Gauge_ClearText_Y="138",
                  Result_Soul_Text_X="656",Result_Soul_Text_Y="177",Result_Soul_Fire_X="656",Result_Soul_Fire_Y="177")
    config.update(Game_Chara_X="0",Game_Chara_Balloon_X="0",Result_NamePlate_X="110")
    config.update(Game_Balloon_Roll_Number_X="298",
                  Game_Balloon_Roll_Number_Y="126",Game_Balloon_Balloon_Number_X="426",Game_Balloon_Balloon_Number_Y="204",
                  SongLoading_Transition="fade",
                  SongLoading_Plate_X="640",SongLoading_Plate_Y="350",SongLoading_Plate_ReferencePoint="Center",
                  SongLoading_Title_ReferencePoint="Center",SongLoading_SubTitle_ReferencePoint="Center",
                  SongLoading_Title_Y="322",SongLoading_SubTitle_Y="374",
                  SongLoading_Title_BackColor="#FFFFFF",SongLoading_SubTitle_BackColor="#FFFFFF")
    for key in ("Game_Chara_Bounds","Menu_Chara_Bounds","Result_Chara_Bounds"):
        config.pop(key,None)
    senote_y = LANE_SUB_Y + LANE_SUB_HEIGHT/2 - JUDGE_ORIGIN[1] - SENOTE_SIZE[1]/2
    config.update(Game_SENote_Size="136,30",Game_SENotes_Offset_X="-3,-3",
                  Game_SENotes_Offset_Y=f"{senote_y:g},{senote_y:g}")
    # Crown/rank positions are top-left anchored in difficulty selection.
    for key, shift in (("SongSelect_Difficulty_Crown_1P_X",6), ("SongSelect_Difficulty_Crown_1P_Y",5),
                       ("SongSelect_Difficulty_ScoreRank_1P_X",5), ("SongSelect_Difficulty_ScoreRank_1P_Y",4)):
        config[key] = ",".join(str(float(v)-shift) for v in config[key].split(","))
    combo_balloon_artwork()
    # Author INI anchors for OpenTaiko's draw formula; no renderer-only centering.
    # Center the visible digit + label block inside the bubble, including
    # the font's actual ink margins rather than the atlas cell padding.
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
                  Game_Balloon_Combo_Number_X=f"{combo_center[0]-36*2-40/2:g}",Game_Balloon_Combo_Number_Y=f"{digit_y:g}",
                  Game_Balloon_Combo_Number_Ex_X=f"{combo_center[0]-36*2.5-40/2:g}",Game_Balloon_Combo_Number_Ex_Y=f"{digit_y:g}",
                  Game_Balloon_Combo_Number_Size="40,48",Game_Balloon_Combo_Number_Interval="36,0",
                  Game_Balloon_Combo_Text_X=f"{label_x:g}",Game_Balloon_Combo_Text_Y=f"{label_y:g}",
                  Game_Balloon_Combo_Text_Ex_X=f"{label_x:g}",Game_Balloon_Combo_Text_Ex_Y=f"{label_y:g}",
                  Game_Balloon_Combo_Text_Rect="0,96,120,32")
    config.update(JUDGE_METER_CONFIG)
    (DEST / "SkinConfig.ini").write_text("\n".join(f"{k}={v}" for k,v in config.items())+"\n", encoding="utf-8")
    (DEST / "TjaPocketSkin.ini").write_text("id=pocket-simple\nname=Pocket Simple\ninstallDirectory=skins/pocket-simple\ndefault=true\n", encoding="utf-8")
    (DEST / "TjaPocketConfig.ini").write_text("[TjaPocket]\nfont_locale=ja\nfont_main=Fonts/NotoSansJP-Medium.ttf\nfont_box=Fonts/NotoSansJP-Medium.ttf\ntouch_drum_visible=1\n", encoding="utf-8")
    (DEST / "TjaPocketGameplay.ini").write_text(f"""[Gameplay]
resolution_x={CANVAS[0]}
resolution_y={CANVAS[1]}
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
    shutil.copyfile(FONT, DEST / "Fonts" / FONT.name)
    licenses = REFERENCE / "Fonts/Licenses"
    for license in licenses.rglob("*"):
        if license.is_file() and "noto" in license.name.lower():
            shutil.copyfile(license, DEST / "Fonts" / license.name)

    for path in ("3_SongSelect/Background.png", "6_Result/Background.png"):
        image(path, (1280,720), lambda d,s: d.rectangle((0,0,1280,8), fill=RED), PAPER)
    loading_artwork()
    nameplate_artwork()
    image("Modules/NamePlate/Textures/Base.png",(330,81),panel)
    for name in ("1P.png", "Dan_Base.png", "Title/0/0.png"):
        image("Modules/NamePlate/Textures/"+name,(1,1),lambda d,s: None)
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
    for index in range(6): image(f"3_SongSelect/Table/{index}.png",(1,1),lambda d,s: None)
    digits("3_SongSelect/Bpm_Number.png",(22,32),columns=10)
    generate_notes()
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
    digits("5_Game/11_Balloon/Number_Roll.png",(24,32),columns=10)
    image("5_Game/11_Balloon/Fuseroll/Fuse.png",(240,72),lambda d,s: (panel(d,s),label(d,(56,36),"残り",24,"#d98139")))
    digits("5_Game/11_Balloon/Fuseroll/Number_Fuse.png",(24,32),columns=10,fill="#d98139")
    digits("5_Game/11_Balloon/Kusudama/Kusudama_Number.png",(40,48),columns=10,fill="#ad508e")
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
    image("5_Game/6_Taiko/1P_Background.png",(JUDGE_ORIGIN[0],LANE_SUB_Y+LANE_SUB_HEIGHT-JUDGE_ORIGIN[1]),lambda d,s:None,"#CEDFE9")
    image("5_Game/6_Taiko/Don.png",(120,120),lambda d,s: d.ellipse((19,19,100,100),fill=RED))
    image("5_Game/6_Taiko/Ka.png",(120,120),lambda d,s: d.ellipse((5,5,114,114),outline=BLUE,width=12))
    digits("5_Game/6_Taiko/Score.png",(26,34),fill="white",stroke=1)
    digits("5_Game/6_Taiko/Score_1P.png",(26,34),columns=11,fill="white",stroke=1)
    for name in ("Combo.png", "Combo_Big.png"):
        digits("5_Game/6_Taiko/"+name,(40,48),columns=10,fill="white",stroke=2)
    image("5_Game/6_Taiko/Combo_Text.png",(100,24),lambda d,s: label(d,(50,12),"コンボ",18,"white",1))
    digits("6_Result/Number.png",(32,40),2)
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
    image("3_SongSelect/Difficulty_Select/Difficulty_Star.png",(10,14),lambda d,s: label(d,(5,7),"★",12,"#d38816"))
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
                DEST / "Fonts/MPLUSRounded1c-Medium.ttf", DEST / "Fonts/MPlusRounded1c.txt"):
        if old.is_file():
            old.unlink()
    print(f"Generated {sum(1 for p in DEST.rglob('*') if p.is_file())} files, {sum(p.stat().st_size for p in DEST.rglob('*') if p.is_file())} bytes")


if __name__ == "__main__":
    main()
