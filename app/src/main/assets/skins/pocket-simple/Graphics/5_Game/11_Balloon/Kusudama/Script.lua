-- Pocket Simple のくすだま。座標は 1280x720。残り回数はエンジンが札の上に描く。
local state = 0  -- 0 なし, 1 登場, 2 待機, 3 割れた, 4 割れなかった
local t = 0
local ox, oy = 640, 206
local bx, by = 640, 190
local tx, ty = 930, 98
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
