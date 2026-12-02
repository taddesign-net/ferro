//! Merging touching curves into chains (Rhino Join, CloseCrv; ADR 0014
//! §3, §7: `join` stays a relationship, so curves are merged). Lengths in
//! mm.

use crate::geom::{Curve, CurveChain, GeomError, Line};
use crate::math::tol;

/// The curves merged into chains wherever an end meets another curve's
/// end within `VERTEX_TOL`; curves are reversed as needed. Deterministic:
/// each chain starts from the first unused curve in input order, grows at
/// its end and then at its start, always taking the first fitting curve.
/// A curve that touches nothing is a chain of one. Fails with `Degenerate`
/// for no curves.
pub fn merge_curves(curves: &[Curve]) -> Result<Vec<CurveChain>, GeomError> {
    if curves.is_empty() {
        return Err(GeomError::Degenerate);
    }
    let mut used = vec![false; curves.len()];
    let mut out = Vec::new();
    for i in 0..curves.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut chain = vec![curves[i].clone()];
        for at_end in [true, false] {
            loop {
                let head = chain[0].start();
                let tail = chain[chain.len() - 1].end();
                if chain.len() > 1 && head.is_almost_equal(tail) {
                    break;
                }
                let target = if at_end { tail } else { head };
                let found = (0..curves.len()).filter(|j| !used[*j]).find_map(|j| {
                    let c = &curves[j];
                    let fits = |p: crate::math::Point3| p.is_almost_equal(target);
                    match (at_end, fits(c.start()), fits(c.end())) {
                        (true, true, _) | (false, _, true) => Some((j, c.clone())),
                        (true, false, true) | (false, true, false) => Some((j, c.reversed())),
                        _ => None,
                    }
                });
                let Some((j, c)) = found else {
                    break;
                };
                used[j] = true;
                if at_end {
                    chain.push(c);
                } else {
                    chain.insert(0, c);
                }
            }
        }
        out.push(CurveChain::from_curves(chain)?);
    }
    Ok(out)
}

/// Chains merged end to end wherever an end meets another chain's end
/// within `VERTEX_TOL`, reversing chains as needed; closed chains are left
/// alone. Same order rule as [`merge_curves`]. Each result lists the input
/// indices it is made of, the seed first. Fails with `Degenerate` for no
/// chains.
pub fn merge_chains(chains: &[CurveChain]) -> Result<Vec<(CurveChain, Vec<usize>)>, GeomError> {
    if chains.is_empty() {
        return Err(GeomError::Degenerate);
    }
    let mut used = vec![false; chains.len()];
    let mut out = Vec::new();
    for i in 0..chains.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut curves: Vec<Curve> = chains[i].curves().to_vec();
        let mut members = vec![i];
        if !chains[i].is_closed() {
            for at_end in [true, false] {
                loop {
                    let head = curves[0].start();
                    let tail = curves[curves.len() - 1].end();
                    if head.is_almost_equal(tail) {
                        break;
                    }
                    let target = if at_end { tail } else { head };
                    let found = (0..chains.len())
                        .filter(|j| !used[*j] && !chains[*j].is_closed())
                        .find_map(|j| {
                            let c = &chains[j];
                            let on = |p: crate::math::Point3| p.is_almost_equal(target);
                            match (at_end, on(c.start()), on(c.end())) {
                                (true, true, _) | (false, _, true) => Some((j, c.clone())),
                                (true, false, true) | (false, true, false) => {
                                    Some((j, c.reversed()))
                                }
                                _ => None,
                            }
                        });
                    let Some((j, c)) = found else {
                        break;
                    };
                    used[j] = true;
                    members.push(j);
                    if at_end {
                        curves.extend(c.into_curves());
                    } else {
                        let mut v = c.into_curves();
                        v.extend(curves);
                        curves = v;
                    }
                }
            }
        }
        out.push((CurveChain::from_curves(curves)?, members));
    }
    Ok(out)
}

/// The chain closed with a line from its end to its start (Rhino
/// CloseCrv); an already closed chain comes back unchanged. Fails with
/// `ShortCurve` when the gap is above `VERTEX_TOL` but below
/// `SHORT_CURVE_TOL`.
pub fn close_chain(chain: &CurveChain) -> Result<CurveChain, GeomError> {
    if chain.is_closed() {
        return Ok(chain.clone());
    }
    if chain.start().distance_to(chain.end()) < tol::SHORT_CURVE_TOL {
        return Err(GeomError::ShortCurve);
    }
    let mut curves = chain.curves().to_vec();
    curves.push(Curve::Line(Line::from_points(chain.end(), chain.start())?));
    CurveChain::from_curves(curves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Point3, Vec3};

    fn line(a: (f64, f64), b: (f64, f64)) -> Curve {
        Curve::Line(
            Line::from_points(Point3::new(a.0, a.1, 0.0), Point3::new(b.0, b.1, 0.0)).unwrap(),
        )
    }

    #[test]
    fn merges_in_any_order_and_direction() {
        let parts = [
            line((1000.0, 0.0), (1000.0, 1000.0)),
            line((5000.0, 0.0), (6000.0, 0.0)),
            line((1000.0, 0.0), (0.0, 0.0)),
            line((0.0, 1000.0), (1000.0, 1000.0)),
        ];
        let chains = merge_curves(&parts).unwrap();
        assert_eq!(chains.len(), 2);
        assert_eq!(chains[0].curves().len(), 3);
        assert!(chains[0]
            .start()
            .is_almost_equal(Point3::new(0.0, 0.0, 0.0)));
        assert!(chains[0]
            .end()
            .is_almost_equal(Point3::new(0.0, 1000.0, 0.0)));
        assert_eq!(chains[1].curves().len(), 1);
        assert_eq!(merge_curves(&[]), Err(GeomError::Degenerate));
    }

    #[test]
    fn gaps_at_the_tolerance_edge() {
        let a = line((0.0, 0.0), (1000.0, 0.0));
        let near = Curve::Line(
            Line::from_points(
                Point3::new(1000.005, 0.0, 0.0),
                Point3::new(2000.0, 0.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(merge_curves(&[a.clone(), near]).unwrap().len(), 1);
        let off = Curve::Line(
            Line::from_points(
                Point3::new(1000.015, 0.0, 0.0),
                Point3::new(2000.0, 0.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(merge_curves(&[a, off]).unwrap().len(), 2);
    }

    #[test]
    fn close_chain_adds_a_line() {
        let open = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
        ])
        .unwrap();
        let closed = close_chain(&open).unwrap();
        assert!(closed.is_closed() && closed.curves().len() == 3);
        assert_eq!(close_chain(&closed).unwrap(), closed);
        let tiny = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(0.0, 0.3, 0.0) + Vec3::ZERO,
        ])
        .unwrap();
        assert_eq!(close_chain(&tiny), Err(GeomError::ShortCurve));
    }
    #[test]
    fn chains_merge_as_wholes_and_closed_chains_stay() {
        let l = |a: (f64, f64), b: (f64, f64)| {
            Curve::Line(
                Line::from_points(Point3::new(a.0, a.1, 0.0), Point3::new(b.0, b.1, 0.0)).unwrap(),
            )
        };
        let ch = |cs: Vec<Curve>| CurveChain::from_curves(cs).unwrap();
        let a = ch(vec![
            l((0.0, 0.0), (1000.0, 0.0)),
            l((1000.0, 0.0), (1000.0, 1000.0)),
        ]);
        let b = ch(vec![l((2000.0, 1000.0), (1000.0, 1000.0))]);
        let sq = ch(vec![
            l((5000.0, 0.0), (6000.0, 0.0)),
            l((6000.0, 0.0), (6000.0, 1000.0)),
            l((6000.0, 1000.0), (5000.0, 0.0)),
        ]);
        let c = ch(vec![l((-1000.0, 0.0), (0.0, 0.0))]);
        let out = merge_chains(&[a, b, sq, c]).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].1, vec![0, 1, 3]);
        assert_eq!(out[0].0.curves().len(), 4);
        assert!(out[0]
            .0
            .start()
            .is_almost_equal(Point3::new(-1000.0, 0.0, 0.0)));
        assert!(out[0]
            .0
            .end()
            .is_almost_equal(Point3::new(2000.0, 1000.0, 0.0)));
        assert_eq!(out[1].1, vec![2]);
        assert!(merge_chains(&[]).is_err());
        for (gap, joined) in [(0.005, true), (0.02, false)] {
            let x = ch(vec![l((0.0, 0.0), (1000.0, 0.0))]);
            let y = ch(vec![l((1000.0 + gap, 0.0), (2000.0, 0.0))]);
            assert_eq!(merge_chains(&[x, y]).unwrap().len() == 1, joined, "{gap}");
        }
    }
}
