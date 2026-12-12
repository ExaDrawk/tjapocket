-- OpenTaiko v0.5.0 draws this legacy 1280x720 upper background in engine code:
-- TJAPlayer3/Stages/07.Game/Taiko/CAct演奏Drums背景.cs (CAct演奏Drums背景).
-- 0.5 skins therefore ship the images without a script.  This app-owned
-- reproduction keeps that behaviour for any skin whose legacy
-- Graphics/5_Game/5_Background/0 folder has the standard image set.
--
-- Clear layer: CStage演奏画面共通.cs:1641-1652 starts ClearIn at gauge >= 80,
-- and 1666-1668 ends it below 80.  CAct演奏Drums背景.cs:465-467 then draws
-- the clear layer at opacity 0, so it disappears.  Reaching 80 again fades
-- in from 0 (ClearIn resets the timer), which is what clearAt does here.
--
-- Not reproduced: the 2P upper band (CAct演奏Drums背景.cs:134-149, i = 1).
-- Pocket has no 2P play and no 2P art to verify against, so only band 0 runs.
local elapsed = 0
local clearAt = nil
local widths = {}
local heights = {}
function init()
    for _, prefix in ipairs({"1P_Up_", "Clear_Up_"}) do
        for _, suffix in ipairs({"1st", "2nd", "3rd"}) do
            local file = prefix .. suffix .. ".png"
            func:AddGraph(file)
            widths[file] = func:GetTextureWidth(file)
            heights[file] = func:GetTextureHeight(file)
        end
    end
end
function update()
    elapsed = elapsed + deltaTime * 1000
    if gauge[0] >= 80 then
        if clearAt == nil then clearAt = elapsed end
    else
        clearAt = nil
    end
end
local function layers(prefix, opacity)
    local first = prefix .. "1st.png"
    local second = prefix .. "2nd.png"
    local third = prefix .. "3rd.png"
    func:SetOpacity(opacity, first)
    func:SetOpacity(opacity, second)
    func:SetOpacity(opacity, third)
    local x = 1 + math.floor(elapsed / 16) % widths["1P_Up_1st.png"]
    local y = 1 + math.floor(elapsed / 70) % heights["1P_Up_2nd.png"]
    local countX = math.floor(1280 / widths[first]) + 1
    local countY = math.floor(308 / heights[second]) + 1
    for i = 0, countX do
        for row = 1, countY do
            func:DrawGraph(i * widths[first] - x, 185 - row * heights[first] + y, first)
            func:DrawGraph(i * widths[second] - x, 370 - row * heights[second] - y, second)
        end
    end
    local phase = 1 + math.floor(elapsed / 3) % 600
    local tx, ty
    if phase <= 270 then
        tx = phase * 0.9258
        ty = math.sin(phase * math.pi / 270) * 40
    else
        tx = 250 + (phase - 270) * 0.24
        if phase <= 490 then ty = -math.sin((phase - 270) * math.pi / 170) * 15
        else ty = -math.sin(220 * math.pi / 170) * 15 + (phase - 490) / 110 * math.sin(220 * math.pi / 170) * 15 end
    end
    for i = 0, math.floor(1280 / widths[third]) + 1 do
        func:DrawGraph(i * widths[third] - tx, -ty, third)
    end
end
function draw()
    layers("1P_Up_", 255)
    if clearAt ~= nil then
        layers("Clear_Up_", math.floor(math.min(100, math.floor((elapsed - clearAt) / 2)) * 255 / 100))
    end
end
