-- OpenTaiko v0.5.0 draws this legacy 1280x720 lower background in engine code:
-- TJAPlayer3/Stages/07.Game/Taiko/CAct演奏Drums背景.cs (CAct演奏Drums背景).
-- 0.5 skins therefore ship the images without a script.  This app-owned
-- reproduction keeps that behaviour for any skin whose legacy
-- Graphics/5_Game/5_Background/0 folder has the standard image set.
--
-- Clear layer: same gauge >= 80 / < 80 rules as the upper background
-- (CStage演奏画面共通.cs:1641-1652, 1666-1668; CAct演奏Drums背景.cs:713-718).
-- Reaching 80 again fades in from 0.
--
-- The whole lower layer is hidden when `!bDoublePlay && difficulty != Dan`
-- (CAct演奏Drums背景.cs:704).  That gate lives in Rust
-- (`legacy_down_visible` in lib.rs), because this script has no course state.
local elapsed = 0
local clearAt = nil
local width = 1
function init()
    func:AddGraph("Down.png")
    func:AddGraph("Down_Clear.png")
    func:AddGraph("Down_Scroll.png")
    width = func:GetTextureWidth("Down_Scroll.png")
end
function update()
    elapsed = elapsed + deltaTime * 1000
    if gauge[0] >= 80 then
        if clearAt == nil then clearAt = elapsed end
    else
        clearAt = nil
    end
end
function draw()
    func:DrawGraph(0, 360, "Down.png")
    if clearAt ~= nil then
        local opacity = math.floor(math.min(100, math.floor((elapsed - clearAt) / 2)) * 255 / 100)
        func:SetOpacity(opacity, "Down_Clear.png")
        func:SetOpacity(opacity, "Down_Scroll.png")
        func:DrawGraph(0, 360, "Down_Clear.png")
        local offset = 1 + math.floor(elapsed / 4) % width
        for i = 0, math.floor(1280 / width) + 1 do
            func:DrawGraph(i * width - offset, 360, "Down_Scroll.png")
        end
    end
end
