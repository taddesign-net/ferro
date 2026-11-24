//! Typed values of the value box (VCB, ADR 0012 §5). The grammar is pure:
//! lengths and angles are read by the caller's unit parsers, so display
//! units are converted to mm / radians here, at the edge.

use ferro_core::{Point3, Vec3};

/// A named field value (`h=3000`, `s=30°`, `n=18`), read every way it can
/// be; the method takes the reading its key needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldValue {
    /// The bare number as typed (counts such as `n=18`).
    pub number: Option<f64>,
    /// Read as a length, mm.
    pub length: Option<f64>,
    /// Read as an angle, radians.
    pub angle: Option<f64>,
}

/// One typed value.
#[derive(Debug, Clone, PartialEq)]
pub enum VcbValue {
    /// `3000`: a length along the current direction, mm.
    Length(f64),
    /// `a,b`: a per-step pair, mm.
    Pair(f64, f64),
    /// `[x,y,z]`: an absolute pick in model coordinates, mm.
    Absolute(Point3),
    /// `<dx,dy,dz>`: a pick relative to the last pick, mm.
    Relative(Vec3),
    /// `<45` or `3000<45`: the next segment's angle in the draw plane from
    /// its u axis (radians), with an optional length (mm).
    Angle { length: Option<f64>, angle: f64 },
    /// `*n`: array copies.
    Array(u32),
    /// `/n`: divide into parts.
    Divide(u32),
    /// `12s`: segment count.
    Segments(u32),
    /// `key=value`: a named field; the key is lower case.
    Field { key: String, value: FieldValue },
}

/// Parsers for the caller's display units: text → mm, text → radians.
pub struct Units<'a> {
    pub length: &'a dyn Fn(&str) -> Option<f64>,
    pub angle: &'a dyn Fn(&str) -> Option<f64>,
}

/// Read the value box text. Tokens are separated by spaces (`+3000 *4`,
/// `o=600 s=30°`); an empty text is an empty list (finish, §6). Fails with
/// the message shown by the cursor, naming what could not be read.
pub fn parse(text: &str, u: &Units) -> Result<Vec<VcbValue>, String> {
    let mut out = Vec::new();
    let mut loose: Vec<&str> = Vec::new();
    for tok in tokens(text) {
        match special(tok, u)? {
            Some(v) => {
                flush(&mut loose, &mut out, u)?;
                out.push(v);
            }
            None => loose.push(tok),
        }
    }
    flush(&mut loose, &mut out, u)?;
    Ok(out)
}

/// Whitespace-separated tokens; text inside `[...]` or `<...>` stays one.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, None::<usize>);
    for (i, c) in text.char_indices() {
        match c {
            '[' if text[i..].contains(']') => depth += 1,
            '<' if text[i..].contains('>') => depth += 1,
            ']' | '>' => depth -= 1,
            _ => {}
        }
        if c.is_whitespace() && depth <= 0 {
            if let Some(s) = start.take() {
                out.push(&text[s..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

/// Plain lengths separated by spaces belong together (`10' 6"`); a comma
/// or semicolon makes a pair.
fn flush(loose: &mut Vec<&str>, out: &mut Vec<VcbValue>, u: &Units) -> Result<(), String> {
    if loose.is_empty() {
        return Ok(());
    }
    let text = loose.join(" ");
    loose.clear();
    let parts: Vec<&str> = text
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let vals: Vec<f64> = parts.iter().map(|p| len(p, u)).collect::<Result<_, _>>()?;
    out.push(match vals.as_slice() {
        [a] => VcbValue::Length(*a),
        [a, b] => VcbValue::Pair(*a, *b),
        _ => return Err(format!("{text:?}: type one length or a pair a,b")),
    });
    Ok(())
}

fn len(p: &str, u: &Units) -> Result<f64, String> {
    let p = p.trim();
    let p = p.strip_prefix('+').unwrap_or(p);
    (u.length)(p).ok_or_else(|| format!("cannot read {p:?} as a length"))
}

fn count(p: &str, what: &str) -> Result<u32, String> {
    match p.trim().parse::<u32>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!("{what} needs a whole number of at least 1")),
    }
}

fn three(inner: &str, u: &Units) -> Result<[f64; 3], String> {
    let v: Vec<f64> = inner
        .split([',', ';'])
        .map(|p| len(p, u))
        .collect::<Result<_, _>>()?;
    <[f64; 3]>::try_from(v.as_slice()).map_err(|_| "type three values x,y,z".to_string())
}

/// A token with its own syntax, or `None` for a plain length.
fn special(tok: &str, u: &Units) -> Result<Option<VcbValue>, String> {
    if let Some(inner) = tok.strip_prefix('[') {
        let inner = inner
            .strip_suffix(']')
            .ok_or("close the point with ]".to_string())?;
        let [x, y, z] = three(inner, u)?;
        return Ok(Some(VcbValue::Absolute(Point3::new(x, y, z))));
    }
    if let Some((before, rest)) = tok.split_once('<') {
        let inner = rest.strip_suffix('>').unwrap_or(rest);
        let n = inner.split([',', ';']).count();
        if n == 3 {
            if !before.trim().is_empty() || !rest.ends_with('>') {
                return Err("type a relative point as <dx,dy,dz>".into());
            }
            let [x, y, z] = three(inner, u)?;
            return Ok(Some(VcbValue::Relative(Vec3::new(x, y, z))));
        }
        if n != 1 {
            return Err("inside <…> type one angle or three values dx,dy,dz".into());
        }
        let angle = (u.angle)(inner.trim())
            .ok_or_else(|| format!("cannot read {:?} as an angle", inner.trim()))?;
        let length = if before.trim().is_empty() {
            None
        } else {
            Some(len(before, u)?)
        };
        return Ok(Some(VcbValue::Angle { length, angle }));
    }
    if let Some(n) = tok.strip_prefix('*') {
        return Ok(Some(VcbValue::Array(count(n, "*n")?)));
    }
    if let Some(n) = tok.strip_prefix('/') {
        return Ok(Some(VcbValue::Divide(count(n, "/n")?)));
    }
    if let Some((k, v)) = tok.split_once('=') {
        let key = k.trim().to_ascii_lowercase();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(format!("{k:?} is not a field name (e.g. h=3000)"));
        }
        let value = FieldValue {
            number: v.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
            length: (u.length)(v.trim()),
            angle: (u.angle)(v.trim()),
        };
        if value.number.is_none() && value.length.is_none() && value.angle.is_none() {
            return Err(format!("cannot read {:?} for {key}=", v.trim()));
        }
        return Ok(Some(VcbValue::Field { key, value }));
    }
    if let Some(n) = tok.strip_suffix(['s', 'S']) {
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            return Ok(Some(VcbValue::Segments(count(n, "segments")?)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mm(t: &str) -> Option<f64> {
        let t = t.trim();
        if let Some(m) = t.strip_suffix('m').and_then(|x| x.parse::<f64>().ok()) {
            return Some(m * 1000.0);
        }
        t.parse::<f64>().ok().filter(|v| v.is_finite())
    }
    fn deg(t: &str) -> Option<f64> {
        t.trim()
            .trim_end_matches('°')
            .parse::<f64>()
            .ok()
            .map(f64::to_radians)
    }
    fn p(t: &str) -> Result<Vec<VcbValue>, String> {
        parse(
            t,
            &Units {
                length: &mm,
                angle: &deg,
            },
        )
    }

    #[test]
    fn every_form_of_the_grammar() {
        assert_eq!(p("3000"), Ok(vec![VcbValue::Length(3000.0)]));
        assert_eq!(p("4m,3m"), Ok(vec![VcbValue::Pair(4000.0, 3000.0)]));
        assert_eq!(
            p("[1000, 2000, 3000]"),
            Ok(vec![VcbValue::Absolute(Point3::new(
                1000.0, 2000.0, 3000.0
            ))])
        );
        assert_eq!(
            p("<0,0,-500>"),
            Ok(vec![VcbValue::Relative(Vec3::new(0.0, 0.0, -500.0))])
        );
        let a = p("<45").unwrap();
        assert!(
            matches!(a[0], VcbValue::Angle { length: None, angle } if (angle - 45f64.to_radians()).abs() < 1e-12)
        );
        let a = p("3000<30").unwrap();
        assert!(
            matches!(a[0], VcbValue::Angle { length: Some(l), angle } if l == 3000.0 && (angle - 30f64.to_radians()).abs() < 1e-12)
        );
        assert_eq!(
            p("+3000 *4"),
            Ok(vec![VcbValue::Length(3000.0), VcbValue::Array(4)])
        );
        assert_eq!(p("/5"), Ok(vec![VcbValue::Divide(5)]));
        assert_eq!(p("12s"), Ok(vec![VcbValue::Segments(12)]));
        let f = p("o=600 s=30°").unwrap();
        match (&f[0], &f[1]) {
            (VcbValue::Field { key: k0, value: v0 }, VcbValue::Field { key: k1, value: v1 }) => {
                assert_eq!((k0.as_str(), k1.as_str()), ("o", "s"));
                assert_eq!(v0.length, Some(600.0));
                assert!((v1.angle.unwrap() - 30f64.to_radians()).abs() < 1e-12);
                assert_eq!(v1.length, None, "° is not a length");
            }
            _ => panic!("{f:?}"),
        }
        assert_eq!(p("  "), Ok(vec![]));
    }

    #[test]
    fn refusals_name_the_problem() {
        assert!(p("<1,2>").unwrap_err().contains("three"));
        assert!(p("[1,2]").unwrap_err().contains("three"));
        assert!(p("[1,2,3").unwrap_err().contains(']'));
        assert!(p("*0").is_err());
        assert!(p("*x").is_err());
        assert!(p("1,2,3").is_err());
        assert!(p("abc").unwrap_err().contains("abc"));
        assert!(p("h=").is_err());
        assert!(p("1=2").is_err());
        assert!(p("<abc").is_err());
    }

    #[test]
    fn an_open_angle_does_not_swallow_the_next_token() {
        let v = p("<45 h=3000").unwrap();
        assert_eq!(v.len(), 2);
        assert!(matches!(v[1], VcbValue::Field { ref key, .. } if key == "h"));
        let v = p("10' 6\"").unwrap_err();
        assert!(
            v.contains("10'"),
            "loose tokens are read as one length: {v}"
        );
    }

    #[test]
    fn tolerance_and_extreme_values() {
        // A length at the vertex tolerance and one 5 km away read exactly.
        assert_eq!(p("0.01"), Ok(vec![VcbValue::Length(0.01)]));
        assert_eq!(
            p("[5000000,0,0]"),
            Ok(vec![VcbValue::Absolute(Point3::new(5.0e6, 0.0, 0.0))])
        );
        assert!(p("inf").is_err());
    }
}
