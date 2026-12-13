//! Colour arithmetic shared by themes, LS_COLORS and pictures.

const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];

fn cube_index(v: i32) -> i32 {
    if v < 48 {
        0
    } else if v < 115 {
        1
    } else {
        ((v - 35) / 40).min(5)
    }
}

/// Nearest xterm-256 colour (colour cube or grey ramp).
pub fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let (ri, gi, bi) = (cube_index(r), cube_index(g), cube_index(b));
    let (cr, cg, cb) = (LEVELS[ri as usize], LEVELS[gi as usize], LEVELS[bi as usize]);
    let cube_d = (cr - r).pow(2) + (cg - g).pow(2) + (cb - b).pow(2);
    let avg = (r + g + b) / 3;
    let gray_i = if avg < 8 { 0 } else { ((avg - 3) / 10).min(23) };
    let gv = 8 + 10 * gray_i;
    let gray_d = (gv - r).pow(2) + (gv - g).pow(2) + (gv - b).pow(2);
    let cube = (16 + 36 * ri + 6 * gi + bi) as u8;
    // only use the grey ramp for nearly neutral pixels: plain distance often
    // prefers grey for dark saturated colours, which washes pictures out
    if r.max(g).max(b) - r.min(g).min(b) > 16 && cube_d < 3 * gray_d {
        return cube;
    }
    if gray_d < cube_d {
        (232 + gray_i) as u8
    } else {
        cube
    }
}

/// A quantiser for a terminal with `ncolors` colours: rgb -> colour index.
pub fn quantizer(ncolors: i32) -> impl Fn(u8, u8, u8) -> u8 {
    let palette: Vec<(u8, u8, u8)> = (0..ncolors.min(16)).map(crate::themes::approx_rgb).collect();
    move |r, g, b| {
        if ncolors >= 256 {
            return rgb_to_256(r, g, b);
        }
        let mut best = 0;
        let mut best_d = i32::MAX;
        for (i, &(pr, pg, pb)) in palette.iter().enumerate() {
            let d = (pr as i32 - r as i32).pow(2) + (pg as i32 - g as i32).pow(2) + (pb as i32 - b as i32).pow(2);
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        best as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_hue() {
        assert_eq!(rgb_to_256(255, 0, 0), 196);
        assert_eq!(rgb_to_256(128, 128, 128), 244);
        assert_eq!(rgb_to_256(0, 0, 0), 16);
    }
}
