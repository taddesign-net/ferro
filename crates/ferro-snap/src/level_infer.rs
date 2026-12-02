//! Level inference for 3D picks (ADR 0012 §8): which level an element's
//! base and top belong to, from the z of the picks. Elevations in mm.

use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::ElementId;

/// A level and its elevation (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelRef {
    pub id: ElementId,
    pub elevation: f64,
}

/// A base level and the offset above it (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Base {
    pub level: ElementId,
    pub elevation: f64,
    pub offset: f64,
}

/// Where an element with a height ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Top {
    /// Attached to a level with an offset (mm).
    Level { level: ElementId, offset: f64 },
    /// Unconnected, with its height above the base (mm).
    Height(f64),
}

fn sorted(levels: &[LevelRef]) -> Vec<LevelRef> {
    let mut v: Vec<LevelRef> = levels
        .iter()
        .copied()
        .filter(|l| l.elevation.is_finite())
        .collect();
    v.sort_by(|a, b| a.elevation.total_cmp(&b.elevation).then(a.id.cmp(&b.id)));
    v
}

/// The base of picks whose lowest z is `z_min`: the highest level at or
/// below `z_min + VERTEX_TOL`, else the lowest level with a negative
/// offset. The offset is exactly 0 within `VERTEX_TOL`. `None` without
/// levels.
pub fn base(levels: &[LevelRef], z_min: f64) -> Option<Base> {
    let v = sorted(levels);
    let l = v
        .iter()
        .rev()
        .find(|l| l.elevation <= z_min + VERTEX_TOL)
        .or_else(|| v.first())?;
    let off = z_min - l.elevation;
    Some(Base {
        level: l.id,
        elevation: l.elevation,
        offset: if off.abs() <= VERTEX_TOL { 0.0 } else { off },
    })
}

/// The top of an element from `base` up to `z_top`: the level at `z_top`
/// (offset 0, within `VERTEX_TOL`); the next level up with an offset when
/// the height reaches the level-to-level height; otherwise unconnected.
pub fn top(levels: &[LevelRef], base: &Base, z_top: f64) -> Top {
    let v = sorted(levels);
    let z0 = base.elevation + base.offset;
    if let Some(l) = v
        .iter()
        .find(|l| l.elevation > z0 + VERTEX_TOL && (l.elevation - z_top).abs() <= VERTEX_TOL)
    {
        return Top::Level {
            level: l.id,
            offset: 0.0,
        };
    }
    if let Some(next) = v.iter().find(|l| l.elevation > base.elevation + VERTEX_TOL) {
        let storey = next.elevation - base.elevation;
        if z_top - z0 >= storey - VERTEX_TOL {
            return Top::Level {
                level: next.id,
                offset: z_top - next.elevation,
            };
        }
    }
    Top::Height(z_top - z0)
}

/// The level right above `level`, if any.
pub fn next_up(levels: &[LevelRef], level: ElementId) -> Option<LevelRef> {
    let v = sorted(levels);
    let i = v.iter().position(|l| l.id == level)?;
    v.get(i + 1).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lv() -> Vec<LevelRef> {
        vec![
            LevelRef {
                id: ElementId(2),
                elevation: 3000.0,
            },
            LevelRef {
                id: ElementId(1),
                elevation: 0.0,
            },
        ]
    }

    #[test]
    fn base_level_and_offset() {
        let b = base(&lv(), 3000.0 - VERTEX_TOL * 0.5).unwrap();
        assert_eq!((b.level, b.offset), (ElementId(2), 0.0));
        let b = base(&lv(), 3000.0 - VERTEX_TOL * 2.0).unwrap();
        assert_eq!(b.level, ElementId(1));
        assert!((b.offset - (3000.0 - VERTEX_TOL * 2.0)).abs() < 1e-9);
        let b = base(&lv(), -500.0).unwrap();
        assert_eq!((b.level, b.offset), (ElementId(1), -500.0));
        let b = base(&lv(), 5.0e6).unwrap();
        assert_eq!(b.level, ElementId(2));
        assert!(base(&[], 0.0).is_none());
    }

    #[test]
    fn top_snaps_to_a_level_or_stays_unconnected() {
        let b = base(&lv(), 0.0).unwrap();
        assert_eq!(
            top(&lv(), &b, 3000.0 + VERTEX_TOL * 0.5),
            Top::Level {
                level: ElementId(2),
                offset: 0.0
            }
        );
        match top(&lv(), &b, 3500.0) {
            Top::Level { level, offset } => {
                assert_eq!(level, ElementId(2));
                assert!((offset - 500.0).abs() < 1e-9);
            }
            t => panic!("{t:?}"),
        }
        assert_eq!(top(&lv(), &b, 2400.0), Top::Height(2400.0));
        // From the top level there is no next one: unconnected.
        let b2 = base(&lv(), 3000.0).unwrap();
        assert_eq!(top(&lv(), &b2, 6000.0), Top::Height(3000.0));
        assert_eq!(
            next_up(&lv(), ElementId(1)).map(|l| l.id),
            Some(ElementId(2))
        );
        assert_eq!(next_up(&lv(), ElementId(2)), None);
    }
}
