//! A cover's base color for the glow behind pages and the player.
//! The image is scaled down to 24×24 pixels; saturated pixels count more.

use gpui_kit::{Hsla, hsla};

/// Loads the image and returns a dark, saturated base color.
pub async fn of(url: String) -> Option<Hsla> {
    let bytes = crate::rt::run(async move {
        let r = reqwest::get(&url).await.ok()?.error_for_status().ok()?;
        r.bytes().await.ok().map(|b| b.to_vec())
    })
    .await?;
    let img = image::load_from_memory(&bytes)
        .ok()?
        .thumbnail(24, 24)
        .to_rgb8();
    let (mut r, mut g, mut b, mut w_sum, mut sat_sum, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
    for p in img.pixels() {
        let [pr, pg, pb] = p.0.map(|c| c as f32 / 255.0);
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        // Very dark and very bright pixels carry hardly any color
        let w = 0.05 + sat * sat * (1.0 - (max - 0.6).abs());
        r += pr * w;
        g += pg * w;
        b += pb * w;
        w_sum += w;
        sat_sum += sat;
        n += 1.0;
    }
    if w_sum <= 0.0 {
        return None;
    }
    let c: Hsla = gpui_kit::Rgba {
        r: r / w_sum,
        g: g / w_sum,
        b: b / w_sum,
        a: 1.0,
    }
    .into();
    if sat_sum / n < 0.08 {
        // Black-and-white cover: neutral gray
        return Some(hsla(0., 0., 0.32, 1.));
    }
    Some(hsla(c.h, c.s.clamp(0.35, 0.7), c.l.clamp(0.3, 0.42), 1.))
}
