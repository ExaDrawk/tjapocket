use super::*;

pub(crate) struct Draw<'frame, 'pixels> {
    pub(crate) frame: &'frame mut Frame<'pixels>,
    pub(crate) scale: f32,
    pub(crate) font: Option<&'frame mut GlyphFont>,
}

impl Draw<'_, '_> {
    pub(crate) fn tex(
        &mut self,
        texture: Option<&Texture>,
        position: (f32, f32),
        tint: u32,
        opacity: f32,
    ) {
        let Some(texture) = texture else { return };
        if opacity <= 0.001 {
            return;
        }
        texture.blit_tinted_with_opacity(
            self.frame,
            0,
            0,
            texture.width,
            texture.height,
            position.0 * self.scale,
            position.1 * self.scale,
            texture.width as f32 * self.scale,
            texture.height as f32 * self.scale,
            opacity,
            tint,
        );
    }

    /// A texture drawn scaled around its centre with the GL linear filter.
    pub(crate) fn scaled(
        &mut self,
        texture: &Texture,
        (cx, cy): (f32, f32),
        scale: f32,
        tint: u32,
        opacity: f32,
    ) {
        if opacity <= 0.001 {
            return;
        }
        let w = texture.width as f32 * scale;
        let h = texture.height as f32 * scale;
        let (x, y) = (cx - w / 2.0, cy - h / 2.0);
        if tint == WHITE {
            self.frame.with_opacity(opacity, |frame| {
                texture.blit_linear(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * self.scale,
                    y * self.scale,
                    w * self.scale,
                    h * self.scale,
                );
            });
        } else {
            texture.blit_tinted_with_opacity(
                self.frame,
                0,
                0,
                texture.width,
                texture.height,
                x * self.scale,
                y * self.scale,
                w * self.scale,
                h * self.scale,
                opacity,
                tint,
            );
        }
    }

    pub(crate) fn center(&mut self, texture: &Texture, (x, y): (f32, f32)) {
        self.tex(
            Some(texture),
            (
                x - texture.width as f32 / 2.0,
                y - texture.height as f32 / 2.0,
            ),
            WHITE,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text(
        &mut self,
        text: &str,
        position: (f32, f32),
        size: f32,
        width: f32,
        anchor: (f32, f32),
        fill: u32,
        outline: u32,
    ) {
        self.text_as(
            text,
            position,
            size,
            width,
            anchor,
            fill,
            outline,
            crate::fonts::TextPath::GlyphCached,
            true,
            0.0,
        );
    }

    /// A line from a `TEXT:Create` font drawn with `GetText(...):DrawAtAnchor`: the whole-string
    /// texture, anchored on its padded box (`LuaText`, not `LuaGlyphText`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_string(
        &mut self,
        text: &str,
        position: (f32, f32),
        size: f32,
        width: f32,
        anchor: (f32, f32),
        fill: u32,
        outline: u32,
    ) {
        self.text_as(
            text,
            position,
            size,
            width,
            anchor,
            fill,
            outline,
            crate::fonts::TextPath::StringTexture,
            true,
            0.0,
        );
    }

    /// The PC's manual `GetText` draws (`drawNumStr` and the ExamValue ordinal) centre the
    /// texture's visible height (`ot.Height - 25`, `standard_dan_contents_draw.lua:461-462`),
    /// not its padded box: the line sits half of the 25 px bottom pad (12.5 px) lower.
    pub(crate) fn text_string_visible(
        &mut self,
        text: &str,
        position: (f32, f32),
        size: f32,
        width: f32,
        fill: u32,
        outline: u32,
    ) {
        self.text_as(
            text,
            position,
            size,
            width,
            (0.5, 0.5),
            fill,
            outline,
            crate::fonts::TextPath::StringTexture,
            true,
            crate::fonts::TEXT_TEXTURE_PAD / 2.0,
        );
    }

    /// A `drawNumStr` number: the PC's pre-baked digit textures are positioned by their visible
    /// left edge (`draw_x = vis_x - 25`), so the layout point anchors the ink, not the 25 px pad.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_number(
        &mut self,
        text: &str,
        position: (f32, f32),
        size: f32,
        width: f32,
        anchor: (f32, f32),
        fill: u32,
        outline: u32,
    ) {
        self.text_as(
            text,
            position,
            size,
            width,
            anchor,
            fill,
            outline,
            crate::fonts::TextPath::StringTexture,
            false,
            0.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_as(
        &mut self,
        text: &str,
        position: (f32, f32),
        size: f32,
        width: f32,
        anchor: (f32, f32),
        fill: u32,
        outline: u32,
        path: crate::fonts::TextPath,
        box_anchor: bool,
        nudge: f32,
    ) {
        let Some(font) = self.font.as_deref_mut() else {
            return;
        };
        if text.is_empty() || size <= 0.0 || width <= 0.0 {
            return;
        }
        // `Font:Draw` anchors the padded box itself; the 25 px padding is
        // already part of the shared renderer (no caller-side shift). The
        // `drawNumStr` helpers anchor the ink instead.
        crate::fonts::draw_lua_text(
            font,
            self.frame,
            &crate::fonts::LuaText {
                text,
                position,
                anchor,
                points: size,
                scale: 1.0,
                max_width: width,
                fill,
                outline,
                outline_scale: 1.0,
                box_anchor,
                opacity: 1.0,
                shadow: None,
                nudge,
                path,
            },
            self.scale,
        );
    }
}
