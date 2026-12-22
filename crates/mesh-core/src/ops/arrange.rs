//! Modelleri tablaya dizme: XY kutuları raflara yerleştirilir, bütün dizim (0, 0) etrafında ortalanır.

/// `sizes`: kutu ölçüleri (x, y). Dönen: her kutunun yeni merkezi.
pub fn arrange(sizes: &[[f32; 2]], gap: f32) -> Vec<[f32; 2]> {
    let area: f32 = sizes.iter().map(|s| (s[0] + gap) * (s[1] + gap)).sum();
    let width = sizes.iter().fold(area.sqrt() * 1.1, |w, s| w.max(s[0] + gap));
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[b][1].total_cmp(&sizes[a][1]));
    let mut out = vec![[0.0; 2]; sizes.len()];
    let (mut x, mut y, mut row, mut right) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in order {
        let s = sizes[i];
        if x > 0.0 && x + s[0] > width {
            y += row + gap;
            (x, row) = (0.0, 0.0);
        }
        out[i] = [x + s[0] / 2.0, y + s[1] / 2.0];
        x += s[0] + gap;
        right = right.max(x - gap);
        row = row.max(s[1]);
    }
    let c = [right / 2.0, (y + row) / 2.0];
    out.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_overlap_and_centered() {
        let sizes = [[40., 25.], [10., 60.], [87., 12.], [5., 5.], [40., 25.], [40., 25.]];
        let at = arrange(&sizes, 5.0);
        for i in 0..sizes.len() {
            for j in 0..i {
                let apart = (0..2).any(|k| (at[i][k] - at[j][k]).abs() >= (sizes[i][k] + sizes[j][k]) / 2.0 + 4.99);
                assert!(apart, "{i} {j} {at:?}");
            }
        }
        for k in 0..2 {
            let lo = (0..6).map(|i| at[i][k] - sizes[i][k] / 2.0).fold(f32::MAX, f32::min);
            let hi = (0..6).map(|i| at[i][k] + sizes[i][k] / 2.0).fold(f32::MIN, f32::max);
            assert!((lo + hi).abs() < 1e-3);
        }
    }
}
