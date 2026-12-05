//! IFC4 export (D-75, milestone 3): STEP physical file (ISO 10303-21),
//! Reference View style.
//!
//! * Spatial structure: project → site → building → one storey per level
//!   marked as a building storey (other levels are not storeys).
//! * Walls, slabs, doors, windows and Forms (by their category's IFC class)
//!   with tessellated body geometry (`IfcTriangulatedFaceSet`) in millimetres,
//!   placed at the project origin (Internal Origin, D-04).
//! * Wall and slab types with material layer sets; doors and windows fill
//!   `IfcOpeningElement`s that void their wall.
//! * Base quantities (`Qto_WallBaseQuantities`, `Qto_SlabBaseQuantities`)
//!   and `Pset_FerroCommon.FerroUid` for round trips.
//! * Material property sets (`Pset_MaterialCommon`, `Pset_MaterialThermal`,
//!   `Pset_MaterialMechanical`, `Pset_FerroMaterial`) and type
//!   `ThermalTransmittance` when materials carry data, with SI units.
//! * Project parameter values in property sets: the definition's IFC mapping,
//!   else a set named after its group as Revit exports it (`Phasing`,
//!   `Construction`, `Graphics`, `Text`, `Mechanical`…).
//!
//! * Phases (ADR 0006): with phases, the file shows the export phase (the
//!   last by default): elements not built yet or already demolished are left
//!   out, the others get `Pset_<Class>Common.Status` = `NEW`, `EXISTING`,
//!   `DEMOLISH` or `TEMPORARY` (IFC4 `PEnum_ElementStatus`). Phases are not
//!   IFC products and are not exported themselves.
//!
//! * Design options (ADR 0006): the file shows the primary combination
//!   (`export_ifc_combination` for another one); option sets and options
//!   are not exported. An option layer that does not apply fails the export
//!   with `ferro.io.design_option` rather than writing a wrong model.
//!
//! * Worksets (ADR 0020 §10): each user workset is an `IfcGroup` with
//!   `ObjectType` `"Workset"` assigned its elements (`IfcRelAssignsToGroup`).
//! * Annotation (ADR 0016 §7): model-scope text notes and dimensions as
//!   `IfcAnnotation`s with `IfcTextLiteralWithExtent` + `IfcTextStyle` and
//!   curve sets; view-scope annotation and tags with
//!   [`IfcOptions::view_annotation`] ([`export_ifc_with`]).
//!
//! GlobalIds are the element uids in IFC's base-64 encoding, so a re-export
//! keeps the same ids.

use crate::IoError;
use ferro_core::algo::{body_mesh, Kernel};
use ferro_core::model::bim::{CompoundStructure, OpeningKind};
use ferro_core::model::opening::{opening_kind, opening_size};
use ferro_core::model::structure_quantities::StructureQuantities;
use ferro_core::model::{generate, join};
use ferro_core::model::{
    keys, Category, Document, Element, ElementBody, ElementId, FoundationKind, ParamValue, Uid,
};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

mod annotation;
mod envelope;
mod mep;
mod params;
mod worksets;

pub use annotation::IfcOptions;

const IFC_B64: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/// IFC GlobalId (22 characters) of a 128-bit uid.
pub fn ifc_guid(u: u128) -> String {
    let mut out = String::with_capacity(22);
    // First character carries the top 2 bits, then 21 × 6 bits.
    out.push(IFC_B64[((u >> 126) & 0x3) as usize] as char);
    for i in (0..21).rev() {
        out.push(IFC_B64[((u >> (i * 6)) & 0x3f) as usize] as char);
    }
    out
}

/// Deterministic uid for IFC-only objects (project, site, relations...),
/// derived from a name so re-exports keep their ids.
fn derived(name: &str) -> String {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in name.as_bytes() {
        h ^= *b as u128;
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    ifc_guid(h)
}

/// STEP string literal (ISO 10303-21 escapes; non-ASCII as \X2\ hex).
fn s(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                out.push_str("\\X2\\");
                for u in c.encode_utf16(&mut buf) {
                    let _ = write!(out, "{:04X}", u);
                }
                out.push_str("\\X0\\");
            }
        }
    }
    out.push('\'');
    out
}

/// STEP real: always with a decimal point.
fn f(x: f64) -> String {
    let x = if x.abs() < 1e-12 { 0.0 } else { x };
    let t = format!("{x}");
    if t.contains('.') || t.contains('e') || t.contains('E') {
        t.replace('e', "E")
    } else {
        format!("{t}.")
    }
}

/// An `IfcCompoundPlaneAngleMeasure` for an angle in decimal degrees:
/// `(degrees,minutes,seconds,millionths-of-a-second)`. IFC4 requires every
/// component to have the angle's sign, so -33.87° is `(-33,-52,-12,0)`.
/// Non-finite input gives `$`.
fn compound_angle(deg: f64) -> String {
    if !deg.is_finite() {
        return "$".into();
    }
    // Whole millionths of an arc second, rounded once so 16.05 is exact.
    let total = (deg.abs() * 3600.0 * 1e6).round() as i64;
    let sign = if deg < 0.0 && total != 0 { -1 } else { 1 };
    let d = total / 3_600_000_000;
    let m = total / 60_000_000 % 60;
    let sec = total / 1_000_000 % 60;
    let micro = total % 1_000_000;
    format!(
        "({},{},{},{})",
        sign * d,
        sign * m,
        sign * sec,
        sign * micro
    )
}

fn opt(text: Option<&str>) -> String {
    text.map(s).unwrap_or_else(|| "$".into())
}

struct Writer {
    lines: Vec<String>,
}

impl Writer {
    fn add(&mut self, entity: String) -> usize {
        self.lines.push(entity);
        self.lines.len()
    }

    fn point(&mut self, x: f64, y: f64, z: f64) -> usize {
        self.add(format!("IFCCARTESIANPOINT(({},{},{}))", f(x), f(y), f(z)))
    }

    fn dir(&mut self, x: f64, y: f64, z: f64) -> usize {
        self.add(format!("IFCDIRECTION(({},{},{}))", f(x), f(y), f(z)))
    }

    fn placement(&mut self, relative_to: Option<usize>, z: f64) -> usize {
        let p = self.point(0.0, 0.0, z);
        let ax = self.add(format!("IFCAXIS2PLACEMENT3D(#{p},$,$)"));
        let rel = relative_to
            .map(|r| format!("#{r}"))
            .unwrap_or_else(|| "$".into());
        self.add(format!("IFCLOCALPLACEMENT({rel},#{ax})"))
    }
}

fn ids(v: &[usize]) -> String {
    v.iter()
        .map(|i| format!("#{i}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn color(doc: &Document, e: &Element) -> [f64; 3] {
    let structure = e
        .type_id
        .and_then(|t| doc.get(t))
        .and_then(|t| match &t.body {
            ElementBody::WallType(w) => Some(&w.structure),
            ElementBody::FloorType(f) => Some(&f.structure),
            _ => None,
        });
    if let Some(ElementBody::Material(m)) = structure
        .and_then(|s| s.core_material())
        .and_then(|m| doc.get(m))
        .map(|m| &m.body)
    {
        return m.color.map(|c| c as f64);
    }
    match e.category {
        Category::Doors => [0.62, 0.45, 0.30],
        Category::Windows => [0.62, 0.78, 0.90],
        Category::Floors => [0.82, 0.80, 0.76],
        _ => [0.90, 0.89, 0.85],
    }
}

/// SI units for material and type properties: the named units go into the
/// project's `IfcUnitAssignment` (returned ids); base units used only inside
/// derived units are written but not returned. All are SI base / derived
/// units (kg, K, Pa, kg/m³, W/(m·K), J/(kg·K), 1/K, W/(m²·K)), matching the
/// values stored in `ferro_core::model::material`.
fn property_units(w: &mut Writer) -> Vec<usize> {
    let kg = w.add("IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.)".into());
    let kelvin = w.add("IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.)".into());
    let pascal = w.add("IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)".into());
    // Not assigned (the project length unit is mm): only used below.
    let metre = w.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)".into());
    let watt = w.add("IFCSIUNIT(*,.POWERUNIT.,$,.WATT.)".into());
    let joule = w.add("IFCSIUNIT(*,.ENERGYUNIT.,$,.JOULE.)".into());
    let derived_unit = |w: &mut Writer, kind: &str, parts: &[(usize, i32)]| -> usize {
        let elems: Vec<usize> = parts
            .iter()
            .map(|(u, e)| w.add(format!("IFCDERIVEDUNITELEMENT(#{u},{e})")))
            .collect();
        w.add(format!("IFCDERIVEDUNIT(({}),.{kind}.,$)", ids(&elems)))
    };
    let density = derived_unit(w, "MASSDENSITYUNIT", &[(kg, 1), (metre, -3)]);
    let conductivity = derived_unit(
        w,
        "THERMALCONDUCTANCEUNIT",
        &[(watt, 1), (metre, -1), (kelvin, -1)],
    );
    let specific_heat = derived_unit(
        w,
        "SPECIFICHEATCAPACITYUNIT",
        &[(joule, 1), (kg, -1), (kelvin, -1)],
    );
    let modulus = derived_unit(w, "MODULUSOFELASTICITYUNIT", &[(pascal, 1)]);
    let expansion = derived_unit(w, "THERMALEXPANSIONCOEFFICIENTUNIT", &[(kelvin, -1)]);
    let transmittance = derived_unit(
        w,
        "THERMALTRANSMITTANCEUNIT",
        &[(watt, 1), (metre, -2), (kelvin, -1)],
    );
    vec![
        kg,
        kelvin,
        pascal,
        density,
        conductivity,
        specific_heat,
        modulus,
        expansion,
        transmittance,
    ]
}

/// `IfcMaterialProperties` of a material, one per property set that has
/// values: `Pset_MaterialCommon` (MassDensity), `Pset_MaterialThermal`
/// (ThermalConductivity, SpecificHeatCapacity), `Pset_MaterialMechanical`
/// (YoungModulus, PoissonRatio, ThermalExpansionCoefficient) as named in
/// IFC4, and `Pset_FerroMaterial` for values IFC4 has no material property
/// for (strengths, emissivity, solar absorptance, vapour resistance, GWP per
/// stage with declared unit and EPD source, unit price).
fn material_psets(w: &mut Writer, mat: usize, m: &ferro_core::model::bim::Material) {
    let prop = |w: &mut Writer, name: &str, measure: &str, v: Option<f64>| -> Option<usize> {
        v.filter(|v| v.is_finite()).map(|v| {
            w.add(format!(
                "IFCPROPERTYSINGLEVALUE({},$,{measure}({}),$)",
                s(name),
                f(v)
            ))
        })
    };
    let text = |w: &mut Writer, name: &str, measure: &str, v: Option<&str>| -> Option<usize> {
        v.map(|v| {
            w.add(format!(
                "IFCPROPERTYSINGLEVALUE({},$,{measure}({}),$)",
                s(name),
                s(v)
            ))
        })
    };
    let pset = |w: &mut Writer, name: &str, props: Vec<Option<usize>>| {
        let props: Vec<usize> = props.into_iter().flatten().collect();
        if !props.is_empty() {
            w.add(format!(
                "IFCMATERIALPROPERTIES({},$,({}),#{mat})",
                s(name),
                ids(&props)
            ));
        }
    };
    let ph = m.physical.clone().unwrap_or_default();
    let th = m.thermal.clone().unwrap_or_default();

    let p = vec![prop(
        w,
        "MassDensity",
        "IFCMASSDENSITYMEASURE",
        m.density_kg_m3(),
    )];
    pset(w, "Pset_MaterialCommon", p);
    let p = vec![
        prop(
            w,
            "SpecificHeatCapacity",
            "IFCSPECIFICHEATCAPACITYMEASURE",
            th.specific_heat_j_kgk,
        ),
        prop(
            w,
            "ThermalConductivity",
            "IFCTHERMALCONDUCTIVITYMEASURE",
            th.conductivity_w_mk,
        ),
    ];
    pset(w, "Pset_MaterialThermal", p);
    let p = vec![
        prop(
            w,
            "YoungModulus",
            "IFCMODULUSOFELASTICITYMEASURE",
            ph.youngs_modulus_pa,
        ),
        // IfcPositiveRatioMeasure: auxetic (ν ≤ 0) values are not written.
        prop(
            w,
            "PoissonRatio",
            "IFCPOSITIVERATIOMEASURE",
            ph.poisson_ratio.filter(|v| *v > 0.0),
        ),
        prop(
            w,
            "ThermalExpansionCoefficient",
            "IFCTHERMALEXPANSIONCOEFFICIENTMEASURE",
            ph.thermal_expansion_per_k,
        ),
    ];
    pset(w, "Pset_MaterialMechanical", p);

    let mut p = vec![
        prop(
            w,
            "CompressiveStrength",
            "IFCPRESSUREMEASURE",
            ph.compressive_strength_pa,
        ),
        prop(
            w,
            "TensileStrength",
            "IFCPRESSUREMEASURE",
            ph.tensile_strength_pa,
        ),
        prop(w, "Emissivity", "IFCNORMALISEDRATIOMEASURE", th.emissivity),
        prop(
            w,
            "SolarAbsorptance",
            "IFCNORMALISEDRATIOMEASURE",
            th.solar_absorptance,
        ),
        prop(
            w,
            "VapourResistanceFactor",
            "IFCPOSITIVERATIOMEASURE",
            th.vapour_resistance_factor,
        ),
    ];
    if let Some(env) = &m.environmental {
        p.push(text(
            w,
            "GWPDeclaredUnit",
            "IFCLABEL",
            Some(env.declared_unit.as_str()),
        ));
        for (k, v) in env.gwp_stages() {
            // e.g. GWP_A1_A3, kg CO2e per declared unit.
            p.push(prop(w, &k.to_uppercase(), "IFCREAL", v));
        }
        p.push(text(w, "EPDSource", "IFCTEXT", env.epd_source.as_deref()));
    }
    if let Some(c) = &m.cost {
        p.push(prop(w, "UnitPrice", "IFCREAL", Some(c.unit_price)));
        p.push(text(w, "Currency", "IFCLABEL", Some(&c.currency)));
        p.push(text(w, "PriceUnit", "IFCLABEL", Some(c.unit.as_str())));
    }
    pset(w, "Pset_FerroMaterial", p);
}

/// Serialise a document as an IFC4 file (primary combination of its design
/// options, last phase). A `cut` row on a wall or slab becomes an
/// `IfcOpeningElement` (the cutter's body) with an `IfcRelVoidsElement`;
/// voids (Forms that only cut) are not exported as products (M5-5.3).
///
/// `kernel` (the session's) regenerates the primary combination when the
/// document has design options, so cuts on elements an option layer
/// changes stay applied (M5-5.6); without one they are written uncut.
pub fn export_ifc(doc: &Document, kernel: Option<&Arc<dyn Kernel>>) -> Result<String, IoError> {
    export_ifc_phase(doc, None, kernel)
}

/// IFC4 export of the document as seen in a design-option `combination`
/// (the primary one by default) and `phase`, regenerated with `kernel`
/// (see [`export_ifc`]).
///
/// Fails with `ferro.io.design_option` when the combination cannot be
/// shown (conflicting or stale option layers, see
/// `ferro_core::ops::design_option_commands::resolve`).
pub fn export_ifc_combination(
    doc: &Document,
    combination: &ferro_core::model::Combination,
    phase: Option<ElementId>,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<String, IoError> {
    let seen = ferro_core::ops::design_option_commands::resolve(doc, combination, kernel).map_err(
        |f| {
            IoError::new(
                "ferro.io.design_option",
                f.iter()
                    .map(|x| format!("{} ({})", x.message, x.code))
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        },
    )?;
    export_resolved(&seen, phase, &IfcOptions::default())
}

/// IFC4 export of the document as it is in `phase` (`None` = the last
/// phase; ignored when the document has no phases), primary combination
/// regenerated with `kernel` (see [`export_ifc`]). See the module docs for
/// how phases are written.
///
/// Fails with `ferro.io.design_option` (see [`export_ifc_combination`]).
pub fn export_ifc_phase(
    doc: &Document,
    phase: Option<ElementId>,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<String, IoError> {
    export_ifc_with(doc, phase, &IfcOptions::default(), kernel)
}

/// [`export_ifc_phase`] with export `options` (view annotation, ADR 0016 §7).
///
/// Fails with `ferro.io.design_option` (see [`export_ifc_combination`]).
pub fn export_ifc_with(
    doc: &Document,
    phase: Option<ElementId>,
    options: &IfcOptions,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<String, IoError> {
    if doc.option_sets().is_empty() {
        return export_resolved(doc, phase, options);
    }
    let seen = ferro_core::ops::design_option_commands::resolve(
        doc,
        &ferro_core::model::Combination::primary(),
        kernel,
    )
    .map_err(|f| {
        IoError::new(
            "ferro.io.design_option",
            f.iter()
                .map(|x| format!("{} ({})", x.message, x.code))
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    export_resolved(&seen, phase, options)
}

/// Export a document whose design options are already resolved.
fn export_resolved(
    doc: &Document,
    phase: Option<ElementId>,
    options: &IfcOptions,
) -> Result<String, IoError> {
    let export_phase = phase
        .filter(|p| doc.phase_index(*p).is_some())
        .or_else(|| doc.phases().last().map(|p| p.id));
    let mut w = Writer { lines: Vec::new() };
    let project_name = doc.project().name.clone();

    // Units and contexts.
    let len = w.add("IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)".into());
    let area = w.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)".into());
    let vol = w.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)".into());
    let ang = w.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)".into());
    let mut unit_ids = vec![len, area, vol, ang];
    // Units of material / type properties, only when there are some, so
    // files without material data are unchanged.
    let has_material_data = doc.elements().any(|e| match &e.body {
        ElementBody::Material(m) => {
            m.physical.is_some()
                || m.thermal.is_some()
                || m.environmental.is_some()
                || m.cost.is_some()
        }
        _ => false,
    });
    if has_material_data || params::has_project_parameters(doc) {
        unit_ids.extend(property_units(&mut w));
    }
    let units = w.add(format!("IFCUNITASSIGNMENT(({}))", ids(&unit_ids)));
    let origin = w.point(0.0, 0.0, 0.0);
    let world = w.add(format!("IFCAXIS2PLACEMENT3D(#{origin},$,$)"));
    let north = w.add("IFCDIRECTION((0.,1.))".into());
    let ctx = w.add(format!(
        "IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{world},#{north})"
    ));
    let body_ctx = w.add(format!(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"
    ));

    let project = w.add(format!(
        "IFCPROJECT({},$,{},$,$,$,$,(#{ctx}),#{units})",
        s(&derived("project")),
        s(&project_name)
    ));
    let site_pl = w.placement(None, 0.0);
    // RefLatitude / RefLongitude / RefElevation from the project's site
    // location (M5-24.3); `$` when the project has none. LongName = place.
    let (long_name, lat, lon, elev) = match &doc.project().settings.location {
        Some(l) => (
            if l.place.trim().is_empty() {
                "$".to_string()
            } else {
                s(l.place.trim())
            },
            compound_angle(l.latitude.deg()),
            compound_angle(l.longitude.deg()),
            // IfcLengthMeasure in the project length unit (mm, see above).
            f(l.elevation.mm()),
        ),
        None => ("$".into(), "$".into(), "$".into(), "$".into()),
    };
    let site = w.add(format!(
        "IFCSITE({},$,'Site',$,$,#{site_pl},$,{long_name},.ELEMENT.,{lat},{lon},{elev},$,$)",
        s(&derived("site"))
    ));
    let bld_pl = w.placement(Some(site_pl), 0.0);
    let building = w.add(format!(
        "IFCBUILDING({},$,{},$,$,#{bld_pl},$,$,.ELEMENT.,$,$,$)",
        s(&derived("building")),
        s(&project_name)
    ));
    w.add(format!(
        "IFCRELAGGREGATES({},$,$,$,#{project},(#{site}))",
        s(&derived("rel:project-site"))
    ));
    w.add(format!(
        "IFCRELAGGREGATES({},$,$,$,#{site},(#{building}))",
        s(&derived("rel:site-building"))
    ));

    // Storeys.
    let mut storey_of: HashMap<ElementId, usize> = HashMap::new();
    let mut storeys = Vec::new();
    for l in doc.levels() {
        let Some(lv) = l.as_level() else { continue };
        if !lv.is_building_storey {
            continue;
        }
        let pl = w.placement(Some(bld_pl), lv.elevation.mm());
        let st = w.add(format!(
            "IFCBUILDINGSTOREY({},$,{},$,$,#{pl},$,$,.ELEMENT.,{})",
            s(&ifc_guid(l.uid.0)),
            s(&l.label()),
            f(lv.elevation.mm())
        ));
        storey_of.insert(l.id, st);
        storeys.push(st);
    }
    if !storeys.is_empty() {
        w.add(format!(
            "IFCRELAGGREGATES({},$,$,$,#{building},({}))",
            s(&derived("rel:building-storeys")),
            ids(&storeys)
        ));
    }
    // Elements on a non-storey level go to the storey below it (or the building).
    let storey_below = |lvl: ElementId| -> Option<ElementId> {
        let z = generate::level_elevation(doc, Some(lvl));
        doc.levels()
            .into_iter()
            .filter(|l| storey_of.contains_key(&l.id))
            .filter(|l| l.as_level().is_some_and(|x| x.elevation.mm() <= z + 1e-6))
            .map(|l| l.id)
            .next_back()
    };
    let container = |e: &Element| e.level_id.and_then(storey_below);

    // Materials.
    let mut material_of: HashMap<ElementId, usize> = HashMap::new();
    for e in doc.elements() {
        if let ElementBody::Material(_) = e.body {
            let m = w.add(format!("IFCMATERIAL({},$,$)", s(&e.label())));
            material_of.insert(e.id, m);
        }
    }
    for e in doc.elements() {
        if let (ElementBody::Material(m), Some(&mat)) = (&e.body, material_of.get(&e.id)) {
            material_psets(&mut w, mat, m);
        }
    }
    let default_material = w.add("IFCMATERIAL('Default',$,$)".into());
    let layer_set = |w: &mut Writer, name: &str, st: &CompoundStructure| -> usize {
        let layers: Vec<usize> = st
            .layers
            .iter()
            .map(|l| {
                let m = l
                    .material
                    .and_then(|m| material_of.get(&m).copied())
                    .unwrap_or(default_material);
                let cat = format!("{:?}", l.function);
                w.add(format!(
                    "IFCMATERIALLAYER(#{m},{},$,$,$,{},$)",
                    f(l.thickness.mm()),
                    s(&cat)
                ))
            })
            .collect();
        w.add(format!(
            "IFCMATERIALLAYERSET(({}),{},$)",
            ids(&layers),
            s(name)
        ))
    };

    // Types.
    let mut type_of: HashMap<ElementId, (usize, usize)> = HashMap::new(); // type → (ifc type, layer set)
    for e in doc.elements() {
        let (class, predefined, st) = match &e.body {
            ElementBody::WallType(t) => ("IFCWALLTYPE", ".STANDARD.", &t.structure),
            ElementBody::FloorType(t) => ("IFCSLABTYPE", ".FLOOR.", &t.structure),
            ElementBody::RoofType(t) => ("IFCROOFTYPE", ".NOTDEFINED.", &t.structure),
            ElementBody::CeilingType(t) => ("IFCCOVERINGTYPE", ".CEILING.", &t.structure),
            _ => continue,
        };
        let ls = layer_set(&mut w, &e.label(), st);
        // Pset_WallCommon / Pset_SlabCommon.ThermalTransmittance when every
        // layer has a conductivity (ISO 6946, see StructureQuantities).
        let u_value = StructureQuantities::from_type(doc, e.id).and_then(|q| q.u_value_w_m2k);
        let u_pset = match u_value {
            Some(u) if has_material_data => {
                let pset_name = match class {
                    "IFCWALLTYPE" => "Pset_WallCommon",
                    "IFCROOFTYPE" => "Pset_RoofCommon",
                    "IFCCOVERINGTYPE" => "Pset_CoveringCommon",
                    _ => "Pset_SlabCommon",
                };
                let p = w.add(format!(
                    "IFCPROPERTYSINGLEVALUE('ThermalTransmittance',$,IFCTHERMALTRANSMITTANCEMEASURE({}),$)",
                    f(u)
                ));
                let ps = w.add(format!(
                    "IFCPROPERTYSET({},$,{},$,(#{p}))",
                    s(&derived(&format!("typepset:{}", e.uid))),
                    s(pset_name)
                ));
                Some(ps)
            }
            _ => None,
        };
        let mut sets: Vec<usize> = u_pset.into_iter().collect();
        sets.extend(
            params::property_sets(&mut w, doc, e)
                .into_iter()
                .map(|(_, ps)| ps),
        );
        let psets = if sets.is_empty() {
            "$".to_string()
        } else {
            format!("({})", ids(&sets))
        };
        let t = w.add(format!(
            "{class}({},$,{},$,$,{psets},$,$,$,{predefined})",
            s(&ifc_guid(e.uid.0)),
            s(&e.label())
        ));
        w.add(format!(
            "IFCRELASSOCIATESMATERIAL({},$,$,$,(#{t}),#{ls})",
            s(&derived(&format!("mat:{}", e.uid)))
        ));
        type_of.insert(e.id, (t, ls));
    }

    // Elements.
    let mut contained: HashMap<Option<ElementId>, Vec<usize>> = HashMap::new();
    let mut by_type: std::collections::BTreeMap<ElementId, Vec<usize>> = Default::default();
    let mut ifc_of: HashMap<ElementId, usize> = HashMap::new();
    let mut styles: HashMap<[u16; 3], usize> = HashMap::new();
    let mut class_of: HashMap<ElementId, String> = HashMap::new();
    for e in doc.elements() {
        let Some(g) = e.geometry() else { continue };
        if !e.category.ifc_product_by_default() {
            continue;
        }
        // A void (a Form that only cuts, M5-5.3) is not a product: its
        // cuts are in the cut elements (and their openings, below).
        if ferro_core::model::cut::is_void(doc, e) {
            continue;
        }
        let status = export_phase.map(|p| doc.phase_status(e, p));
        if status.is_some_and(|st| !st.is_shown()) {
            continue;
        }
        let mesh = body_mesh(g).map_err(|err| IoError::new("ferro.io.mesh", err.to_string()))?;
        if mesh.indices.is_empty() {
            continue;
        }
        // Roofs and stairs are written without a body: their aggregated
        // parts carry it, and an unused shape is invalid IFC.
        let has_body = !matches!(e.body, ElementBody::Roof(_) | ElementBody::Stair(_));
        let faces = has_body.then(|| {
            let pts: Vec<String> = mesh
                .positions
                .iter()
                .map(|p| format!("({},{},{})", f(p.x), f(p.y), f(p.z)))
                .collect();
            let tris: Vec<String> = mesh
                .indices
                .iter()
                .map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1))
                .collect();
            let list = w.add(format!("IFCCARTESIANPOINTLIST3D(({}))", pts.join(",")));
            let closed = if g.is_closed() { ".T." } else { ".F." };
            w.add(format!(
                "IFCTRIANGULATEDFACESET(#{list},$,{closed},({}),$)",
                tris.join(",")
            ))
        });
        let c = color(doc, e);
        let key = c.map(|x| (x * 1000.0).round() as u16);
        let style = match styles.get(&key) {
            Some(st) => *st,
            None => {
                let rgb = w.add(format!(
                    "IFCCOLOURRGB($,{},{},{})",
                    f(c[0]),
                    f(c[1]),
                    f(c[2])
                ));
                let transparency = if e.category == Category::Windows {
                    0.6
                } else {
                    0.0
                };
                let shading = w.add(format!(
                    "IFCSURFACESTYLESHADING(#{rgb},{})",
                    f(transparency)
                ));
                let st = w.add(format!("IFCSURFACESTYLE($,.BOTH.,(#{shading}))"));
                styles.insert(key, st);
                st
            }
        };
        let shape = match faces {
            Some(faces) => {
                w.add(format!("IFCSTYLEDITEM(#{faces},(#{style}),$)"));
                let rep = w.add(format!(
                    "IFCSHAPEREPRESENTATION(#{body_ctx},'Body','Tessellation',(#{faces}))"
                ));
                w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
            }
            // Not referenced: roof and stair entities write `$`.
            None => 0,
        };
        let pl = w.placement(None, 0.0);
        let guid = s(&ifc_guid(e.uid.0));
        let name = opt(Some(&e.label()));
        let entity = match &e.body {
            ElementBody::Wall(_) => {
                format!("IFCWALL({guid},$,{name},$,$,#{pl},#{shape},$,.STANDARD.)")
            }
            ElementBody::Floor(_) => {
                format!("IFCSLAB({guid},$,{name},$,$,#{pl},#{shape},$,.FLOOR.)")
            }
            ElementBody::Opening(o) => match o.kind {
                OpeningKind::Door => format!(
                    "IFCDOOR({guid},$,{name},$,$,#{pl},#{shape},$,{},{},.DOOR.,$,$)",
                    f(o.height.mm()),
                    f(o.width.mm())
                ),
                OpeningKind::Window => format!(
                    "IFCWINDOW({guid},$,{name},$,$,#{pl},#{shape},$,{},{},.WINDOW.,$,$)",
                    f(o.height.mm()),
                    f(o.width.mm())
                ),
            },
            ElementBody::FamilyInstance(_)
                if matches!(e.category, Category::Doors | Category::Windows) =>
            {
                use ferro_core::model::family::keys as fk;
                use ferro_core::model::family_type::length_by_key;
                // A Direct family has no width / height parameters; its
                // opening size comes from its geometry (ADR 0030 §1).
                let (width, height) = match opening_size(doc, e) {
                    Some(o) => (o.width, o.height),
                    None => (
                        length_by_key(doc, e, fk::WIDTH).unwrap_or(0.0),
                        length_by_key(doc, e, fk::HEIGHT).unwrap_or(0.0),
                    ),
                };
                let (class, kind) = if e.category == Category::Doors {
                    ("IFCDOOR", ".DOOR.")
                } else {
                    ("IFCWINDOW", ".WINDOW.")
                };
                format!(
                    "{class}({guid},$,{name},$,$,#{pl},#{shape},$,{},{},{kind},$,$)",
                    f(height),
                    f(width)
                )
            }
            ElementBody::Column(_) => {
                format!("IFCCOLUMN({guid},$,{name},$,$,#{pl},#{shape},$,.COLUMN.)")
            }
            // `BeamUsage::Beam`; a brace (wave C) refines to IfcMember (ADR 0015 §3).
            ElementBody::Beam(_) => {
                format!("IFCBEAM({guid},$,{name},$,$,#{pl},#{shape},$,.BEAM.)")
            }
            // Foundations (ADR 0015 §3): footings refine to their
            // PredefinedType, a foundation slab is a base slab.
            ElementBody::Foundation(fd) => match fd.kind {
                FoundationKind::Isolated => {
                    format!("IFCFOOTING({guid},$,{name},$,$,#{pl},#{shape},$,.PAD_FOOTING.)")
                }
                FoundationKind::Wall => {
                    format!("IFCFOOTING({guid},$,{name},$,$,#{pl},#{shape},$,.STRIP_FOOTING.)")
                }
                FoundationKind::Slab => {
                    format!("IFCSLAB({guid},$,{name},$,$,#{pl},#{shape},$,.BASESLAB.)")
                }
            },
            ElementBody::Roof(r) => envelope::roof_entity(&guid, &name, pl, r),
            ElementBody::Ceiling(_) => {
                format!("IFCCOVERING({guid},$,{name},$,$,#{pl},#{shape},$,.CEILING.)")
            }
            ElementBody::Stair(st) => {
                // The flights, landings and stringers carry the geometry
                // (aggregated below, ADR 0015 §3).
                let kind = stair_predefined_type(st);
                format!("IFCSTAIR({guid},$,{name},$,$,#{pl},$,$,{kind})")
            }
            ElementBody::Railing(_) => {
                format!("IFCRAILING({guid},$,{name},$,$,#{pl},#{shape},$,.GUARDRAIL.)")
            }
            ElementBody::Room(rm) => format!(
                "IFCSPACE({guid},$,{},$,$,#{pl},#{shape},{name},.ELEMENT.,.SPACE.,$)",
                s(&rm.number)
            ),
            _ if mep::entity(doc, e, &guid, &name, pl, shape).is_some() => {
                mep::entity(doc, e, &guid, &name, pl, shape).unwrap_or_default()
            }
            _ => {
                let class = e.category.ifc_class().to_uppercase();
                match class.as_str() {
                    "IFCWALL" => format!("IFCWALL({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCSLAB" => format!("IFCSLAB({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCROOF" => format!("IFCROOF({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCCOLUMN" => format!("IFCCOLUMN({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCBEAM" => format!("IFCBEAM({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCFURNITURE" => format!("IFCFURNITURE({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                    "IFCCOVERING" => format!("IFCCOVERING({guid},$,{name},$,$,#{pl},#{shape},$,.CEILING.)"),
                    _ => format!("IFCBUILDINGELEMENTPROXY({guid},$,{name},$,$,#{pl},#{shape},$,.NOTDEFINED.)"),
                }
            }
        };
        let entity_class = entity.split('(').next().unwrap_or_default().to_string();
        let id = w.add(entity);
        if matches!(e.body, ElementBody::Roof(_)) {
            envelope::roof_parts(&mut w, doc, e, id, body_ctx, Some(style))?;
        }
        ifc_of.insert(e.id, id);
        class_of.insert(e.id, entity_class.clone());
        let host_container = match opening_kind(doc, e) {
            Some(_) => e.host_id.and_then(|h| doc.get(h)).and_then(container),
            None => container(e),
        };
        contained.entry(host_container).or_default().push(id);
        if let Some(t) = e.type_id.filter(|t| type_of.contains_key(t)) {
            by_type.entry(t).or_default().push(id);
        }

        // Properties and quantities.
        let uid_prop = w.add(format!(
            "IFCPROPERTYSINGLEVALUE('FerroUid',$,IFCIDENTIFIER({}),$)",
            s(&e.uid.to_string())
        ));
        let pset = w.add(format!(
            "IFCPROPERTYSET({},$,'Pset_FerroCommon',$,(#{uid_prop}))",
            s(&derived(&format!("pset:{}", e.uid)))
        ));
        w.add(format!(
            "IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{id}),#{pset})",
            s(&derived(&format!("relpset:{}", e.uid)))
        ));
        if let Some(st) = status {
            status_pset(&mut w, e, id, &entity_class, st);
        }
        params::relate(&mut w, doc, e, id);
        let lenp = |k: &str| match e.param(k) {
            Some(ParamValue::Length(l)) => Some(l.mm()),
            _ => None,
        };
        let volume = match e.param(keys::VOLUME) {
            Some(ParamValue::Volume(v)) => Some(v / 1e9),
            _ => None,
        };
        let mut q = Vec::new();
        let (qto, measures): (&str, Vec<(&str, Option<f64>)>) = match &e.body {
            ElementBody::Wall(_) => (
                "Qto_WallBaseQuantities",
                vec![
                    ("Length", lenp(keys::LENGTH)),
                    ("Height", lenp(keys::HEIGHT)),
                    ("Width", lenp(keys::THICKNESS)),
                ],
            ),
            ElementBody::Floor(_) => (
                "Qto_SlabBaseQuantities",
                vec![("Depth", lenp(keys::THICKNESS))],
            ),
            ElementBody::Roof(_) => ("Qto_RoofBaseQuantities", vec![]),
            ElementBody::Ceiling(_) => (
                "Qto_CoveringBaseQuantities",
                vec![("Width", lenp(keys::THICKNESS))],
            ),
            // Profile elements (ADR 0015 §5): axis length.
            ElementBody::Column(c) => (
                "Qto_ColumnBaseQuantities",
                vec![(
                    "Length",
                    ferro_core::model::column::column_axis(doc, e, c)
                        .ok()
                        .map(|(a, b)| a.distance_to(b)),
                )],
            ),
            ElementBody::Beam(b) => (
                "Qto_BeamBaseQuantities",
                vec![("Length", Some(b.curve.length()))],
            ),
            ElementBody::Foundation(fd) => {
                let depth = g.bounding_box().map(|bb| bb.max.z - bb.min.z);
                if fd.kind == FoundationKind::Slab {
                    ("Qto_SlabBaseQuantities", vec![("Depth", depth)])
                } else {
                    ("Qto_FootingBaseQuantities", vec![("Height", depth)])
                }
            }
            // MEP curves (ADR 0019 §10): length between the effective ends.
            ElementBody::MepCurve(c) => (
                mep::qto_name(e.category),
                vec![(
                    "Length",
                    Some({
                        let (ends, _) = ferro_core::model::mep::curve::effective_ends(doc, e, c);
                        ends[0].distance_to(ends[1])
                    }),
                )],
            ),
            _ => ("", vec![]),
        };
        // Profile elements carry no volume parameter: the body gives it.
        let volume = match &e.body {
            ElementBody::Column(_)
            | ElementBody::Beam(_)
            | ElementBody::Foundation(_)
            | ElementBody::MepCurve(_)
                if g.is_closed() =>
            {
                Some(g.volume() / 1e9)
            }
            _ => volume,
        };
        if !qto.is_empty() {
            for (n, v) in measures {
                if let Some(v) = v {
                    q.push(w.add(format!("IFCQUANTITYLENGTH({},$,$,{},$)", s(n), f(v))));
                }
            }
            if let Some(v) = volume {
                q.push(w.add(format!("IFCQUANTITYVOLUME('NetVolume',$,$,{},$)", f(v))));
            }
            if let Some(ParamValue::Area(a)) = e.param(keys::AREA) {
                q.push(w.add(format!("IFCQUANTITYAREA('NetArea',$,$,{},$)", f(a / 1e6))));
            }
            if !q.is_empty() {
                let eq = w.add(format!(
                    "IFCELEMENTQUANTITY({},$,{},$,'Ferro',({}))",
                    s(&derived(&format!("qto:{}", e.uid))),
                    s(qto),
                    ids(&q)
                ));
                w.add(format!(
                    "IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{id}),#{eq})",
                    s(&derived(&format!("relqto:{}", e.uid)))
                ));
            }
        }
        // Layer usage on the wall / slab instance (a roof's layers are on its
        // type: its geometry is in the aggregated slabs).
        if let Some((_, ls)) = e
            .type_id
            .and_then(|t| type_of.get(&t))
            .filter(|_| !matches!(e.body, ElementBody::Roof(_)))
        {
            let (dir, offset) = match &e.body {
                ElementBody::Wall(wl) => {
                    let off = generate::wall_layout(doc, e, wl)
                        .map(|l| -l.ext)
                        .unwrap_or(0.0);
                    (".AXIS2.", off)
                }
                _ => (".AXIS3.", 0.0),
            };
            let usage = w.add(format!(
                "IFCMATERIALLAYERSETUSAGE(#{ls},{dir},.POSITIVE.,{},$)",
                f(offset)
            ));
            w.add(format!(
                "IFCRELASSOCIATESMATERIAL({},$,$,$,(#{id}),#{usage})",
                s(&derived(&format!("matuse:{}", e.uid)))
            ));
        }
    }

    // Grids (ADR 0015 §5): one `IfcGrid` holding every grid as an
    // `IfcGridAxis`; axes running more along Y are U axes, the rest V axes.
    grids(&mut w, doc, body_ctx, &mut contained);
    // MEP ports, port connections and systems (ADR 0019 §10).
    mep::write(&mut w, doc, &ifc_of, building);
    // User worksets as groups (ADR 0020 §10).
    worksets::write(&mut w, doc, &ifc_of);
    // Annotation (ADR 0016 §7): in the storey of its level or its view's.
    for (lvl, id) in annotation::write(&mut w, doc, options, ctx) {
        contained
            .entry(lvl.and_then(storey_below))
            .or_default()
            .push(id);
    }

    // Openings: void the wall, filled by the door / window.
    for e in doc.elements() {
        let Some(o) = opening_size(doc, e) else {
            continue;
        };
        let (Some(&fill), Some(host)) = (ifc_of.get(&e.id), o.host.and_then(|h| doc.get(h))) else {
            continue;
        };
        let Some(&wall) = ifc_of.get(&host.id) else {
            continue;
        };
        let Some(lay) = host
            .as_wall()
            .and_then(|wl| generate::wall_layout(doc, host, wl).ok())
        else {
            continue;
        };
        let Some((st, d, n)) = lay.frame() else {
            continue;
        };
        // Box through the wall: origin at the opening's lower exterior-left corner.
        let a = st + d * (o.position - o.width * 0.5) + n * (lay.ext + 1.0);
        let p = w.point(a.x, a.y, lay.z0 + o.sill);
        let zdir = w.dir(0.0, 0.0, 1.0);
        let xdir = w.dir(d.x, d.y, 0.0);
        let ax = w.add(format!("IFCAXIS2PLACEMENT3D(#{p},#{zdir},#{xdir})"));
        let p2 = w.add("IFCCARTESIANPOINT((0.,0.))".into());
        let ax2 = w.add(format!("IFCAXIS2PLACEMENT2D(#{p2},$)"));
        // Profile in the opening's local XY: width along the wall, depth into it.
        let depth = lay.thickness() + 2.0;
        let prof = w.add(format!(
            "IFCRECTANGLEPROFILEDEF(.AREA.,$,#{ax2},{},{})",
            f(o.width),
            f(depth)
        ));
        // The rectangle is centred on its placement: shift by half sizes.
        let centre = w.point(o.width * 0.5, -depth * 0.5, 0.0);
        let solid_ax = w.add(format!("IFCAXIS2PLACEMENT3D(#{centre},$,$)"));
        let solid = w.add(format!(
            "IFCEXTRUDEDAREASOLID(#{prof},#{solid_ax},#{zdir},{})",
            f(o.height)
        ));
        let rep = w.add(format!(
            "IFCSHAPEREPRESENTATION(#{body_ctx},'Body','SweptSolid',(#{solid}))"
        ));
        let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let lp = w.add(format!("IFCLOCALPLACEMENT($,#{ax})"));
        let opening = w.add(format!(
            "IFCOPENINGELEMENT({},$,'Opening',$,$,#{lp},#{shape},$,.OPENING.)",
            s(&derived(&format!("opening:{}", e.uid)))
        ));
        w.add(format!(
            "IFCRELVOIDSELEMENT({},$,$,$,#{wall},#{opening})",
            s(&derived(&format!("voids:{}", e.uid)))
        ));
        w.add(format!(
            "IFCRELFILLSELEMENT({},$,$,$,#{opening},#{fill})",
            s(&derived(&format!("fills:{}", e.uid)))
        ));
    }

    // Cut relationships (M5-5.3): a cut wall or slab is voided by an
    // `IfcOpeningElement` with the cutter's (uncut) body; the element's own
    // body is already cut. Other cut elements carry only their cut body.
    // Rows made after the export phase are left out.
    let cut_rows: Vec<&ferro_core::model::Relationship> = doc
        .relationships()
        .filter(|r| r.kind == ferro_core::model::RelationshipKind::Cut)
        .filter(|r| match (r.phase, export_phase) {
            (Some(rp), Some(ep)) => doc.phase_index(rp) <= doc.phase_index(ep),
            _ => true,
        })
        .collect();
    let uncut = if cut_rows.is_empty() {
        Default::default()
    } else {
        generate::uncut_bodies(doc)
    };
    for r in cut_rows {
        let (Some(&cutter), Some(&target)) = (r.elements.first(), r.elements.get(1)) else {
            continue;
        };
        let (Some(&host), Some(class)) = (ifc_of.get(&target), class_of.get(&target)) else {
            continue;
        };
        if class != "IFCWALL" && class != "IFCSLAB" {
            continue;
        }
        let Some(body) = uncut.get(&cutter) else {
            continue;
        };
        let mesh = body_mesh(body).map_err(|err| IoError::new("ferro.io.mesh", err.to_string()))?;
        if mesh.indices.is_empty() {
            continue;
        }
        let pts: Vec<String> = mesh
            .positions
            .iter()
            .map(|p| format!("({},{},{})", f(p.x), f(p.y), f(p.z)))
            .collect();
        let tris: Vec<String> = mesh
            .indices
            .iter()
            .map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1))
            .collect();
        let list = w.add(format!("IFCCARTESIANPOINTLIST3D(({}))", pts.join(",")));
        let faces = w.add(format!(
            "IFCTRIANGULATEDFACESET(#{list},$,.T.,({}),$)",
            tris.join(",")
        ));
        let rep = w.add(format!(
            "IFCSHAPEREPRESENTATION(#{body_ctx},'Body','Tessellation',(#{faces}))"
        ));
        let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let pl = w.placement(None, 0.0);
        let opening = w.add(format!(
            "IFCOPENINGELEMENT({},$,'Cut',$,$,#{pl},#{shape},$,.OPENING.)",
            s(&ifc_guid(r.uid.0))
        ));
        w.add(format!(
            "IFCRELVOIDSELEMENT({},$,$,$,#{host},#{opening})",
            s(&derived(&format!("cutvoids:{}", r.uid)))
        ));
    }

    // Wall joins (M5-5.2): every L / T end join as an
    // `IfcRelConnectsPathElements`; the relating wall is the `first` of the
    // pair's `join` row (it runs through), the row's uid its GlobalId.
    // Geometry joins need nothing more: the joined bodies are written.
    for c in join::wall_connections(doc) {
        let (Some(&a), Some(&b)) = (ifc_of.get(&c.relating), ifc_of.get(&c.related)) else {
            continue;
        };
        let at = |x: join::WallConnectionAt| match x {
            join::WallConnectionAt::Start => ".ATSTART.",
            join::WallConnectionAt::End => ".ATEND.",
            join::WallConnectionAt::Path => ".ATPATH.",
        };
        let guid = match c.row {
            Some(u) => ifc_guid(u.0),
            None => {
                let uid = |id: ElementId| doc.get(id).map(|e| e.uid).unwrap_or(Uid(0));
                derived(&format!(
                    "connects:{}:{}:{}",
                    uid(c.relating),
                    uid(c.related),
                    at(c.related_at)
                ))
            }
        };
        w.add(format!(
            "IFCRELCONNECTSPATHELEMENTS({},$,$,$,$,#{a},#{b},(),(),{},{})",
            s(&guid),
            at(c.related_at),
            at(c.relating_at)
        ));
    }

    // Stairs (ADR 0015 §3): each flight, landing and stringer is a product
    // with its own body, aggregated by the IfcStair. Rooms: one
    // IfcRelSpaceBoundary per exported bounding element (derived).
    for e in doc.elements() {
        let Some(&whole) = ifc_of.get(&e.id) else {
            continue;
        };
        match &e.body {
            ElementBody::Stair(st) => {
                let Ok(lay) = ferro_core::model::stair::stair_layout(doc, e, st) else {
                    continue;
                };
                let mut parts = Vec::new();
                for (k, (part, body)) in ferro_core::model::stair::stair_parts(doc, e, &lay)
                    .into_iter()
                    .enumerate()
                {
                    let Some(shape) = tessellated_shape(&mut w, body_ctx, &body)? else {
                        continue;
                    };
                    let pl = w.placement(None, 0.0);
                    let guid = s(&derived(&format!("stairpart:{}:{k}", e.uid)));
                    use ferro_core::model::stair::StairPart;
                    parts.push(w.add(match part {
                        StairPart::Run(i) => {
                            let r = &lay.runs[i];
                            format!(
                                "IFCSTAIRFLIGHT({guid},$,{},$,$,#{pl},#{shape},$,{},{},{},{},{})",
                                s(&format!("Run {}", i + 1)),
                                r.risers,
                                r.risers.saturating_sub(1),
                                f(lay.riser_height),
                                f(r.tread),
                                if r.centre.len() == 2 {
                                    ".STRAIGHT."
                                } else {
                                    ".CURVED."
                                }
                            )
                        }
                        StairPart::Landing(i) => format!(
                            "IFCSLAB({guid},$,{},$,$,#{pl},#{shape},$,.LANDING.)",
                            s(&format!("Landing {}", i + 1))
                        ),
                        StairPart::Stringer(i, right) => format!(
                            "IFCMEMBER({guid},$,{},$,$,#{pl},#{shape},$,.STRINGER.)",
                            s(&format!(
                                "Stringer {} {}",
                                i + 1,
                                if right { "right" } else { "left" }
                            ))
                        ),
                    }));
                }
                if !parts.is_empty() {
                    w.add(format!(
                        "IFCRELAGGREGATES({},$,$,$,#{whole},({}))",
                        s(&derived(&format!("stairparts:{}", e.uid))),
                        ids(&parts)
                    ));
                }
            }
            ElementBody::Room(_) => {
                for b in ferro_core::model::room::room_bounds(doc, e.id) {
                    let Some(&el) = ifc_of.get(&b) else { continue };
                    let uid = doc.get(b).map(|x| x.uid).unwrap_or(Uid(0));
                    w.add(format!(
                        "IFCRELSPACEBOUNDARY({},$,$,$,#{whole},#{el},$,.PHYSICAL.,.NOTDEFINED.)",
                        s(&derived(&format!("bounds:{}:{uid}", e.uid)))
                    ));
                }
            }
            _ => {}
        }
    }

    for (t, elems) in &by_type {
        let (it, _) = type_of[t];
        let uid = doc.get(*t).map(|e| e.uid).unwrap_or(Uid(0));
        w.add(format!(
            "IFCRELDEFINESBYTYPE({},$,$,$,({}),#{it})",
            s(&derived(&format!("type:{uid}"))),
            ids(elems)
        ));
    }
    let mut groups: Vec<_> = contained.into_iter().collect();
    groups.sort_by_key(|(k, _)| *k);
    for (lvl, elems) in groups {
        let (key, relating) = match lvl.and_then(|l| storey_of.get(&l).map(|s| (l, *s))) {
            Some((l, st)) => (format!("contain:{l}"), st),
            None => ("contain:building".to_string(), building),
        };
        w.add(format!(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE({},$,$,$,({}),#{relating})",
            s(&derived(&key)),
            ids(&elems)
        ));
    }

    let mut out = String::new();
    out.push_str("ISO-10303-21;\nHEADER;\n");
    out.push_str("FILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\n");
    let _ = writeln!(
        out,
        "FILE_NAME({},'',(''),(''),{},{},'');",
        s(&format!("{project_name}.ifc")),
        s(&format!("Ferro {}", env!("CARGO_PKG_VERSION"))),
        s("Ferro")
    );
    out.push_str("FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    for (i, l) in w.lines.iter().enumerate() {
        let _ = writeln!(out, "#{}={};", i + 1, l);
    }
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(out)
}

/// `Pset_<Class>Common.Status` (IFC4 `PEnum_ElementStatus`) of an element
/// in the export phase. Classes whose common property set has no `Status`
/// (furniture) get none.
/// Write the document's grids as one `IfcGrid` (ADR 0015 §5), contained in
/// the building. Each grid is an `IfcGridAxis` tagged with its name, its
/// curve a polyline in plan (arcs tessellated). Axes running more along Y
/// are U axes, the others V axes; an empty side is written as `$`.
fn grids(
    w: &mut Writer,
    doc: &Document,
    ctx: usize,
    contained: &mut HashMap<Option<ElementId>, Vec<usize>>,
) {
    let mut u_axes = Vec::new();
    let mut v_axes = Vec::new();
    let mut curves = Vec::new();
    for e in doc.elements() {
        let ElementBody::Grid(g) = &e.body else {
            continue;
        };
        let mut pts: Vec<ferro_core::Point3> = Vec::new();
        for c in &g.curves {
            for p in c.tessellate() {
                if pts.last().is_none_or(|q| !q.is_almost_equal(p)) {
                    pts.push(p);
                }
            }
        }
        let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        let pids: Vec<usize> = pts
            .iter()
            .map(|p| w.add(format!("IFCCARTESIANPOINT(({},{}))", f(p.x), f(p.y))))
            .collect();
        let line = w.add(format!("IFCPOLYLINE(({}))", ids(&pids)));
        curves.push(line);
        let axis = w.add(format!("IFCGRIDAXIS({},#{line},.T.)", s(&e.label())));
        if (b.y - a.y).abs() > (b.x - a.x).abs() {
            u_axes.push(axis);
        } else {
            v_axes.push(axis);
        }
    }
    if curves.is_empty() {
        return;
    }
    let set = |v: &[usize]| {
        if v.is_empty() {
            "$".to_string()
        } else {
            format!("({})", ids(v))
        }
    };
    let cs = w.add(format!("IFCGEOMETRICCURVESET(({}))", ids(&curves)));
    let rep = w.add(format!(
        "IFCSHAPEREPRESENTATION(#{ctx},'FootPrint','GeometricCurveSet',(#{cs}))"
    ));
    let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
    let pl = w.placement(None, 0.0);
    let grid = w.add(format!(
        "IFCGRID({},$,'Grids',$,$,#{pl},#{shape},{},{},$,.RECTANGULAR.)",
        s(&derived("grids")),
        set(&u_axes),
        set(&v_axes)
    ));
    contained.entry(None).or_default().push(grid);
}

fn status_pset(
    w: &mut Writer,
    e: &Element,
    id: usize,
    class: &str,
    status: ferro_core::model::PhaseStatus,
) {
    let pset_name = match class {
        "IFCWALL" => "Pset_WallCommon",
        "IFCSLAB" => "Pset_SlabCommon",
        "IFCDOOR" => "Pset_DoorCommon",
        "IFCWINDOW" => "Pset_WindowCommon",
        "IFCROOF" => "Pset_RoofCommon",
        "IFCCOLUMN" => "Pset_ColumnCommon",
        "IFCBEAM" => "Pset_BeamCommon",
        "IFCCOVERING" => "Pset_CoveringCommon",
        "IFCBUILDINGELEMENTPROXY" => "Pset_BuildingElementProxyCommon",
        _ => return,
    };
    let Some(value) = status.ifc_status() else {
        return;
    };
    let p = w.add(format!(
        "IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL({})),$)",
        s(value)
    ));
    let ps = w.add(format!(
        "IFCPROPERTYSET({},$,{},$,(#{p}))",
        s(&derived(&format!("statuspset:{}", e.uid))),
        s(pset_name)
    ));
    w.add(format!(
        "IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{id}),#{ps})",
        s(&derived(&format!("relstatus:{}", e.uid)))
    ));
}

/// IFC4 `IfcStairTypeEnum` of a stair from its runs.
fn stair_predefined_type(st: &ferro_core::model::Stair) -> &'static str {
    let curved = st.runs.iter().any(|r| {
        r.path
            .iter()
            .any(|c| !matches!(c, ferro_core::geom::Curve::Line(_)))
    });
    match (st.runs.len(), curved) {
        (1, true) => ".SPIRAL_STAIR.",
        (1, false) => ".STRAIGHT_RUN_STAIR.",
        (2, false) => ".TWO_STRAIGHT_RUN_STAIR.",
        _ => ".NOTDEFINED.",
    }
}

/// A body as an `IfcProductDefinitionShape` with one triangulated face
/// set; `None` for an empty body.
fn tessellated_shape(
    w: &mut Writer,
    body_ctx: usize,
    body: &ferro_core::topo::Body,
) -> Result<Option<usize>, IoError> {
    let mesh = body_mesh(body).map_err(|err| IoError::new("ferro.io.mesh", err.to_string()))?;
    if mesh.indices.is_empty() {
        return Ok(None);
    }
    let pts: Vec<String> = mesh
        .positions
        .iter()
        .map(|p| format!("({},{},{})", f(p.x), f(p.y), f(p.z)))
        .collect();
    let tris: Vec<String> = mesh
        .indices
        .iter()
        .map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1))
        .collect();
    let list = w.add(format!("IFCCARTESIANPOINTLIST3D(({}))", pts.join(",")));
    let closed = if body.is_closed() { ".T." } else { ".F." };
    let faces = w.add(format!(
        "IFCTRIANGULATEDFACESET(#{list},$,{closed},({}),$)",
        tris.join(",")
    ));
    let rep = w.add(format!(
        "IFCSHAPEREPRESENTATION(#{body_ctx},'Body','Tessellation',(#{faces}))"
    ));
    Ok(Some(
        w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))")),
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::json;

    pub(crate) fn house() -> Session {
        let mut s = Session::new(Document::new("Nhà mẫu"), Box::new(SequentialIds::new(1)));
        for (name, args) in [
            ("create_level", json!({"name": "Tầng 1", "elevation": 0})),
            ("create_level", json!({"name": "Tầng 2", "elevation": 3300})),
            (
                "create_material",
                json!({"name": "Gạch", "color": "#b5533c"}),
            ),
            (
                "create_wall_type",
                json!({"name": "Tường 220", "layers": [
                {"function": "finish", "thickness": 10},
                {"function": "structure", "thickness": 200, "material": 3},
                {"function": "finish", "thickness": 10}]}),
            ),
            (
                "create_walls",
                json!({"points": [{"x":0,"y":0,"z":0},{"x":0,"y":6000,"z":0},{"x":8000,"y":6000,"z":0},{"x":8000,"y":0,"z":0}],
                "closed": true, "level": 1, "top_level": 2, "wall_type": 4}),
            ),
            (
                "create_opening",
                json!({"wall": 5, "kind": "door", "position": 2000}),
            ),
            (
                "create_opening",
                json!({"wall": 6, "kind": "window", "position": 4000}),
            ),
            (
                "create_floor",
                json!({"points": [{"x":0,"y":0},{"x":8000,"y":0},{"x":8000,"y":6000},{"x":0,"y":6000}], "level": 2}),
            ),
            (
                "create_box",
                json!({"origin": {"x": 10000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
            ),
        ] {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        }
        s
    }

    #[test]
    fn structural_categories_export_their_classes() {
        let mut s = house();
        let user = ExecContext::user();
        let out = s
            .execute(
                AnyCommand::from_tool(
                    "create_box",
                    &json!({"origin": {"x": 50000.0, "y": 0.0, "z": 0.0}, "width": 4000.0, "depth": 300.0, "height": 500.0, "name": "B1"}),
                )
                .unwrap(),
                &user,
            )
            .unwrap();
        let beam = out.output["element"].clone();
        s.execute(
            AnyCommand::from_tool(
                "set_category",
                &json!({"element": beam, "category": "structural_framing"}),
            )
            .unwrap(),
            &user,
        )
        .unwrap();
        let text = export_ifc(s.doc(), None).unwrap();
        assert!(text.contains("IFCBEAM("), "beam class");
        assert!(text.contains("'B1'"));
    }

    /// ADR 0015 §3 / §5: footings export as `IfcFooting` with their
    /// PredefinedType and a foundation slab as an `IfcSlab` `BASESLAB`, with
    /// quantities.
    #[test]
    fn foundations_export_as_footings_and_base_slabs() {
        let mut s = house();
        let user = ExecContext::user();
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .expect("a wall");
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        };
        run(
            "create_foundation",
            json!({"kind": "isolated", "location": {"x": 50000, "y": 0, "z": 0}, "name": "F1"}),
        );
        run("create_foundation", json!({"kind": "wall", "wall": wall}));
        run(
            "create_foundation",
            json!({"kind": "slab", "outline": [{"x": 60000, "y": 0, "z": 0}, {"x": 64000, "y": 0, "z": 0}, {"x": 64000, "y": 3000, "z": 0}]}),
        );
        let text = export_ifc(s.doc(), None).unwrap();
        assert!(text.contains(".PAD_FOOTING.)"), "pad footing");
        assert!(text.contains(".STRIP_FOOTING.)"), "strip footing");
        assert!(text.contains(".BASESLAB.)"), "base slab");
        assert!(text.contains("'Qto_FootingBaseQuantities'"));
        assert!(text.contains("'F1'"));
    }

    /// ADR 0015 §5 (WP4): columns, beams with their quantities, grids as
    /// one `IfcGrid`; reference planes are not exported.
    #[test]
    fn columns_beams_and_grids_export() {
        let mut s = house();
        let user = ExecContext::user();
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        };
        run(
            "create_column",
            json!({"location": {"x": 50000, "y": 0, "z": 0}, "height": 3000, "category": "structural_columns", "name": "C1"}),
        );
        run(
            "create_beam",
            json!({"start": {"x": 50000, "y": 0, "z": 3000}, "end": {"x": 56000, "y": 0, "z": 3000}, "name": "B1"}),
        );
        for (a, b) in [
            ((0, 0), (0, 9000)),
            ((6000, 0), (6000, 9000)),
            ((0, 0), (9000, 0)),
        ] {
            run(
                "create_grid",
                json!({"start": {"x": a.0, "y": a.1, "z": 0}, "end": {"x": b.0, "y": b.1, "z": 0}}),
            );
        }
        run(
            "create_reference_plane",
            json!({"origin": {"x": 0, "y": 0, "z": 0}, "normal": {"x": 1, "y": 0, "z": 0}, "name": "RP-X"}),
        );
        let text = export_ifc(s.doc(), None).unwrap();
        assert!(
            text.contains("IFCCOLUMN(") && text.contains(".COLUMN.)"),
            "column"
        );
        assert!(text.contains("'C1'"));
        assert!(
            text.contains("IFCBEAM(") && text.contains(".BEAM.)"),
            "beam"
        );
        assert!(
            text.contains("'Qto_ColumnBaseQuantities'")
                && text.contains("'Qto_BeamBaseQuantities'")
        );
        assert!(
            text.contains("IFCQUANTITYLENGTH('Length',$,$,6000.,$)"),
            "beam length"
        );
        assert_eq!(text.matches("IFCGRIDAXIS(").count(), 3);
        assert_eq!(text.matches("IFCGRID(").count(), 1);
        assert!(text.contains("IFCGRIDAXIS('1',") && text.contains("IFCGRIDAXIS('3',"));
        assert!(!text.contains("RP-X"), "reference planes are not exported");
    }

    #[test]
    fn views_are_not_exported() {
        let plain = export_ifc(house().doc(), None).unwrap();
        let mut s = house();
        s.execute(
            AnyCommand::from_tool(
                "create_view",
                &json!({"name": "ViewOnly", "view_type": "view_3d"}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let with_view = export_ifc(s.doc(), None).unwrap();
        assert!(!with_view.contains("ViewOnly"));
        assert_eq!(with_view, plain, "a view changes nothing in IFC");
    }

    #[test]
    fn user_worksets_export_as_groups_of_their_elements() {
        let plain = export_ifc(house().doc(), None).unwrap();
        assert!(!plain.contains("IFCGROUP("), "no worksets, no groups");
        let mut s = house();
        let first = exec(&mut s, "create_workset", json!({"name": "Workset1"}));
        let facade = exec(&mut s, "create_workset", json!({"name": "Façade"}));
        let wall = s.doc().elements().find(|e| e.as_wall().is_some()).unwrap();
        let (wall_id, wall_uid) = (wall.id, wall.uid);
        exec(
            &mut s,
            "set_element_workset",
            json!({"elements": [wall_id], "workset": facade}),
        );
        let doc = s.doc();
        let ifc = export_ifc(doc, None).unwrap();
        assert_eq!(ifc, export_ifc(doc, None).unwrap(), "deterministic");
        let ents = entities(&ifc);
        let guid_of = |v: &serde_json::Value| {
            let id: ElementId = serde_json::from_value(v.clone()).unwrap();
            ifc_guid(doc.get(id).unwrap().uid.0)
        };
        let group = |guid: &str| {
            ents.iter()
                .find(|(_, e)| e.starts_with("IFCGROUP(") && e.contains(guid))
                .map(|(n, e)| (*n, *e))
                .unwrap()
        };
        let (g1, e1) = group(&guid_of(&first));
        let (g2, e2) = group(&guid_of(&facade));
        assert!(e1.contains("'Workset1',$,'Workset')"), "{e1}");
        assert!(e2.ends_with("'Workset');"), "{e2}");
        assert_eq!(ifc.matches("IFCGROUP(").count(), 2);

        let members = |g: usize| -> Vec<usize> {
            let rel = ents
                .values()
                .find(|e| {
                    e.starts_with("IFCRELASSIGNSTOGROUP(") && e.ends_with(&format!(",#{g});"))
                })
                .unwrap();
            let mut r = refs(rel);
            r.pop();
            r
        };
        let wall_product = ents
            .iter()
            .find(|(_, e)| e.contains(&ifc_guid(wall_uid.0)) && e.starts_with("IFCWALL"))
            .map(|(n, _)| *n)
            .unwrap();
        assert_eq!(members(g2), [wall_product]);
        let rest = members(g1);
        assert!(!rest.contains(&wall_product));
        let products = ents
            .values()
            .filter(|e| {
                e.starts_with("IFCWALL") || e.starts_with("IFCSLAB") || e.starts_with("IFCDOOR")
            })
            .count();
        assert!(rest.len() + 1 >= products, "{} of {products}", rest.len());
        assert!(
            rest.iter()
                .all(|n| !ents[n].starts_with("IFCBUILDINGSTOREY")),
            "levels are storeys, not products"
        );
    }

    #[test]
    fn renovation_status_is_written_for_the_export_phase() {
        let plain = export_ifc(house().doc(), None).unwrap();
        assert!(!plain.contains("'Status'"), "no phases, no status");
        let mut s = house();
        let form = s
            .doc()
            .elements()
            .find(|e| e.as_form().is_some())
            .unwrap()
            .id;
        for (els, st) in [
            (json!([5]), "demolish"),
            (json!([6]), "new"),
            (json!([form]), "existing"),
        ] {
            s.execute(
                AnyCommand::from_tool(
                    "set_renovation_status",
                    &json!({"elements": els, "status": st}),
                )
                .unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        let doc = s.doc();
        let ifc = export_ifc(doc, None).unwrap();
        for v in ["DEMOLISH", "NEW", "EXISTING"] {
            assert!(
                ifc.contains(&format!(
                    "IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('{v}')),$)"
                )),
                "{v}"
            );
        }
        // The door on the demolished wall 5 still voids and fills it.
        for class in [
            "=IFCOPENINGELEMENT(",
            "=IFCRELVOIDSELEMENT(",
            "=IFCRELFILLSELEMENT(",
        ] {
            assert_eq!(ifc.matches(class).count(), 2, "{class}");
        }
        assert!(ifc.contains("'Pset_WallCommon'"));
        assert!(ifc.contains("'Pset_BuildingElementProxyCommon'"));
        // In the Existing phase the new wall is not built yet: left out.
        let phases: Vec<ElementId> = doc.phases().iter().map(|p| p.id).collect();
        let new_wall = ifc_guid(doc.get(ElementId(6)).unwrap().uid.0);
        assert!(ifc.contains(&new_wall));
        let early = export_ifc_phase(doc, Some(phases[0]), None).unwrap();
        assert!(!early.contains(&new_wall));
        assert!(!early.contains("'DEMOLISH'"));
        assert_eq!(export_ifc_phase(doc, Some(phases[1]), None).unwrap(), ifc);
        // Deterministic.
        assert_eq!(export_ifc(doc, None).unwrap(), ifc);
    }

    /// `#n=...;` lines of an IFC text by entity number.
    fn entities(ifc: &str) -> std::collections::HashMap<usize, &str> {
        ifc.lines()
            .filter_map(|l| {
                let (n, rest) = l.strip_prefix('#')?.split_once('=')?;
                Some((n.parse().ok()?, rest))
            })
            .collect()
    }

    /// The `#n` references in an entity's arguments, in order.
    fn refs(entity: &str) -> Vec<usize> {
        entity
            .split('#')
            .skip(1)
            .filter_map(|t| {
                let d: String = t.chars().take_while(char::is_ascii_digit).collect();
                d.parse().ok()
            })
            .collect()
    }

    /// The origin of the `IfcOpeningElement` derived from `uid` (mm).
    fn opening_origin(ifc: &str, uid: Uid) -> [f64; 3] {
        let ent = entities(ifc);
        let guid = derived(&format!("opening:{uid}"));
        let opening = ent
            .values()
            .find(|e| e.starts_with("IFCOPENINGELEMENT(") && e.contains(&guid))
            .unwrap_or_else(|| panic!("opening of {uid}"));
        let lp = ent[&refs(opening)[0]];
        let ax = ent[&refs(lp)[0]];
        let p = ent[&refs(ax)[0]];
        let inner = p
            .trim_start_matches("IFCCARTESIANPOINT((")
            .trim_end_matches(';')
            .trim_end_matches("))");
        let v: Vec<f64> = inner.split(',').map(|t| t.parse().unwrap()).collect();
        [v[0], v[1], v[2]]
    }

    /// M7-24.17: a door whose family was made Direct and pushed exports its
    /// edited shape and its size from the family geometry.
    #[test]
    fn ifc_door_of_an_edited_direct_family_keeps_its_shape_and_size() {
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
        use ferro_core::Session;
        use serde_json::{json, Value};
        let run = |s: &mut Session, name: &str, args: Value| -> Value {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"))
            .output
        };
        let mut s = Session::new(Document::new("Door"), Box::new(SequentialIds::new(1)));
        let level = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["element"]
            .clone();
        let wall = run(
            &mut s,
            "create_wall",
            json!({"start": {"x":0,"y":0,"z":0}, "end": {"x":5000,"y":0,"z":0}, "level": level, "height": 3000}),
        )["element"]
            .clone();
        run(
            &mut s,
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 2000}),
        );
        let door = s
            .doc()
            .elements()
            .find(|e| e.category == Category::Doors && e.as_family_instance().is_some())
            .unwrap()
            .id;
        let size = opening_size(s.doc(), s.doc().get(door).unwrap()).unwrap();
        run(
            &mut s,
            "set_geometry_source",
            json!({"element": door, "source": "direct"}),
        );
        let body = |s: &Session| s.doc().get(door).unwrap().geometry().unwrap().clone();
        let before = body(&s);
        let up = before
            .face_ids()
            .filter(|f| before.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.5))
            .collect::<Vec<_>>();
        run(
            &mut s,
            "push_pull_face",
            json!({"element": door, "face": up[0], "distance": 100}),
        );
        let after = body(&s);
        assert!(
            after.volume() > before.volume() + 1.0,
            "the push changed the family"
        );
        let ifc = export_ifc(s.doc(), None).unwrap();
        let line = ifc.lines().find(|l| l.contains("=IFCDOOR(")).unwrap();
        let tail = format!(",{},{},.DOOR.,$,$);", f(size.height), f(size.width));
        assert!(line.ends_with(&tail), "{line} (want {tail})");
        let mesh = body_mesh(&after).unwrap();
        let pts: Vec<String> = mesh
            .positions
            .iter()
            .map(|p| format!("({},{},{})", f(p.x), f(p.y), f(p.z)))
            .collect();
        let list = format!("IFCCARTESIANPOINTLIST3D(({}))", pts.join(","));
        assert!(ifc.contains(&list), "the door's edited mesh is written");
    }

    /// M7-20.11: a format 9 file (doors and windows were `Opening` bodies,
    /// now family instances) on walls at 0°, 30°, 45° and 5 km gets one
    /// void and one fill per door and window, at the wall base plus the sill
    /// (doors at 0, windows at 900, the option's window at 0).
    #[test]
    fn format_9_doors_and_windows_void_and_fill_their_walls() {
        use ferro_core::model::Combination;
        let doc = crate::document_from_json(include_str!("../tests/fixtures/openings.v9.fro.json"))
            .unwrap();
        let ifc = export_ifc(&doc, None).unwrap();
        let seen =
            ferro_core::ops::design_option_commands::resolve(&doc, &Combination::primary(), None)
                .unwrap();
        let openings: Vec<_> = seen
            .elements()
            .filter_map(|e| opening_size(&seen, e).map(|o| (e, o)))
            .collect();
        assert_eq!(openings.len(), 10, "9 in the model, 1 from the option");
        assert!(openings
            .iter()
            .all(|(e, _)| matches!(e.body, ElementBody::FamilyInstance(_))));
        for class in [
            "=IFCOPENINGELEMENT(",
            "=IFCRELVOIDSELEMENT(",
            "=IFCRELFILLSELEMENT(",
        ] {
            assert_eq!(ifc.matches(class).count(), openings.len(), "{class}");
        }
        let mut sills = Vec::new();
        for (e, o) in &openings {
            let host = seen.get(o.host.unwrap()).unwrap();
            let lay = generate::wall_layout(&seen, host, host.as_wall().unwrap()).unwrap();
            let (st, d, _) = lay.frame().unwrap();
            let [x, y, z] = opening_origin(&ifc, e.uid);
            assert!((z - (lay.z0 + o.sill)).abs() < 1e-6, "{} sill", e.uid);
            // The origin is on the opening's left edge, offset across the wall.
            let left = st + d * (o.position - o.width * 0.5);
            let along = (x - left.x) * d.x + (y - left.y) * d.y;
            assert!(along.abs() < 1e-6, "{} position", e.uid);
            sills.push(o.sill);
        }
        assert!(
            sills.iter().any(|s| s.abs() < 1e-9) && sills.iter().any(|s| (s - 900.0).abs() < 1e-9)
        );
        assert!(
            openings.iter().any(|(_, o)| {
                let h = seen.get(o.host.unwrap()).unwrap();
                h.as_wall().is_some_and(|_| {
                    generate::wall_layout(&seen, h, h.as_wall().unwrap())
                        .ok()
                        .and_then(|l| l.frame())
                        .is_some_and(|(st, _, _)| st.x.hypot(st.y) > 4.0e6)
                })
            }),
            "the 5 km wall has openings"
        );
    }

    fn exec(s: &mut Session, name: &str, args: serde_json::Value) -> serde_json::Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output["element"]
            .clone()
    }

    #[test]
    fn stairs_railings_and_rooms_export_their_classes() {
        let mut s = house();
        let st = exec(
            &mut s,
            "create_stair",
            json!({"runs": [
                {"start": {"x": 20000.0, "y": 0.0, "z": 0.0}, "end": {"x": 22000.0, "y": 0.0, "z": 0.0}},
                {"start": {"x": 22600.0, "y": 600.0, "z": 0.0}, "end": {"x": 22600.0, "y": 2600.0, "z": 0.0}}],
                "height": 3000}),
        );
        exec(&mut s, "create_railing", json!({"host": st}));
        exec(
            &mut s,
            "create_room_separation_lines",
            json!({"points": [{"x": 30000.0, "y": 0.0, "z": 0.0}, {"x": 34000.0, "y": 0.0, "z": 0.0}, {"x": 34000.0, "y": 3000.0, "z": 0.0}, {"x": 30000.0, "y": 3000.0, "z": 0.0}], "closed": true}),
        );
        exec(
            &mut s,
            "create_room",
            json!({"point": {"x": 32000.0, "y": 1500.0, "z": 0.0}, "number": "007", "name": "Lab"}),
        );
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert!(ifc.contains(".TWO_STRAIGHT_RUN_STAIR."));
        assert_eq!(ifc.matches("IFCSTAIRFLIGHT(").count(), 2);
        assert!(ifc.contains(".LANDING.)"));
        assert!(ifc.contains("IFCRAILING("));
        assert!(ifc.contains("IFCSPACE(") && ifc.contains("'007'") && ifc.contains("'Lab'"));
        // Separation lines are not products: no boundary rows.
        assert!(!ifc.contains("IFCRELSPACEBOUNDARY("));
        let stair = ifc
            .lines()
            .find(|x| x.contains("IFCSTAIR("))
            .and_then(|x| x.split('=').next())
            .unwrap()
            .to_string();
        assert!(ifc
            .lines()
            .any(|x| x.contains("IFCRELAGGREGATES(") && x.contains(&format!("{stair},("))));
    }

    #[test]
    fn rooms_bounded_by_walls_get_space_boundaries() {
        let mut s = house();
        exec(
            &mut s,
            "create_room",
            json!({"point": {"x": 1000.0, "y": 1000.0, "z": 0.0}, "level": 1}),
        );
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert_eq!(ifc.matches("IFCRELSPACEBOUNDARY(").count(), 4);
    }

    #[test]
    fn guids_are_22_chars_and_stable() {
        assert_eq!(ifc_guid(0), "0000000000000000000000");
        assert_eq!(ifc_guid(u128::MAX), "3$$$$$$$$$$$$$$$$$$$$$");
        assert_eq!(ifc_guid(u128::MAX).len(), 22);
        assert_eq!(derived("site"), derived("site"));
        assert_ne!(derived("site"), derived("building"));
    }

    #[test]
    fn compound_angles_carry_the_sign_on_every_part() {
        assert_eq!(compound_angle(16.05), "(16,3,0,0)");
        assert_eq!(compound_angle(108.2), "(108,12,0,0)");
        assert_eq!(compound_angle(-33.87), "(-33,-52,-12,0)");
        assert_eq!(compound_angle(-0.5), "(0,-30,0,0)");
        assert_eq!(compound_angle(0.0), "(0,0,0,0)");
        assert_eq!(compound_angle(-0.0), "(0,0,0,0)");
        // Sub-microsecond noise rounds away; one millionth survives.
        assert_eq!(compound_angle(10.0 + 1e-12), "(10,0,0,0)");
        assert_eq!(compound_angle(1.0 / 3600e6), "(0,0,0,1)");
        assert_eq!(compound_angle(f64::NAN), "$");
    }

    #[test]
    fn site_location_fills_ifcsite() {
        let mut s = house();
        let site_line = |ifc: &str| {
            ifc.lines()
                .find(|l| l.contains("=IFCSITE("))
                .unwrap_or("")
                .to_string()
        };
        let none = export_ifc(s.doc(), None).unwrap();
        assert!(site_line(&none).ends_with(",$,$,.ELEMENT.,$,$,$,$,$);"));
        for (lat, lon, want) in [
            (
                16.05,
                108.2,
                "'Ha Noi',.ELEMENT.,(16,3,0,0),(108,12,0,0),5000.,$,$);",
            ),
            (
                -33.87,
                151.21,
                "'Ha Noi',.ELEMENT.,(-33,-52,-12,0),(151,12,36,0),5000.,$,$);",
            ),
        ] {
            let cmd = AnyCommand::from_tool(
                "set_site_location",
                // Core commands take radians and mm (degrees are an MCP edge).
                &json!({"latitude": f64::to_radians(lat), "longitude": f64::to_radians(lon),
                    "elevation": 5000.0, "place": "Ha Noi"}),
            )
            .unwrap();
            s.execute(cmd, &ExecContext::user()).unwrap();
            let ifc = export_ifc(s.doc(), None).unwrap();
            assert!(site_line(&ifc).ends_with(want), "{}", site_line(&ifc));
            assert_eq!(ifc, export_ifc(s.doc(), None).unwrap(), "deterministic");
        }
    }

    #[test]
    fn cut_rows_on_walls_become_openings_and_voids_are_not_products() {
        let plain = export_ifc(house().doc(), None).unwrap();
        let mut s = house();
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .unwrap()
            .id;
        let bx = s
            .doc()
            .elements()
            .find(|e| e.as_form().is_some())
            .unwrap()
            .id;
        let void = s.doc().next_element_id();
        for (name, args) in [
            // A void box through the first wall (x = 0), cutting it and the
            // box Form.
            (
                "create_box",
                json!({"origin": {"x": -500, "y": 1000, "z": 500}, "width": 1000, "depth": 1000, "height": 1000}),
            ),
            (
                "create_relationship",
                json!({"kind": "cut", "elements": [void, wall]}),
            ),
            (
                "create_relationship",
                json!({"kind": "cut", "elements": [void, bx]}),
            ),
        ] {
            // No kernel here: the bodies stay uncut (with a warning), the
            // rows are exported all the same.
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        }
        let ifc = export_ifc(s.doc(), None).unwrap();
        let count = |t: &str, x: &str| t.matches(x).count();
        assert_eq!(
            count(&ifc, "=IFCOPENINGELEMENT("),
            count(&plain, "=IFCOPENINGELEMENT(") + 1,
            "one opening, for the wall only"
        );
        assert_eq!(
            count(&ifc, "=IFCRELVOIDSELEMENT("),
            count(&plain, "=IFCRELVOIDSELEMENT(") + 1
        );
        assert_eq!(
            count(&ifc, "=IFCBUILDINGELEMENTPROXY("),
            count(&plain, "=IFCBUILDINGELEMENTPROXY("),
            "the void is not a product"
        );
        let row = s.doc().relationships().next().unwrap().uid;
        assert!(ifc.contains(&format!("IFCOPENINGELEMENT('{}'", ifc_guid(row.0))));
        assert_eq!(ifc, export_ifc(s.doc(), None).unwrap(), "deterministic");
    }

    #[test]
    fn wall_joins_become_path_connections() {
        let mut s = house();
        let run = |s: &mut Session, name: &str, args: serde_json::Value| {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        };
        // Walls 5..8 form a closed loop; wall 6 runs through at its corner
        // with 5, and the corner of 7 and 8 is disallowed.
        let o = run(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [6, 5]}),
        );
        let row: Uid = o.output["relationship"].as_str().unwrap().parse().unwrap();
        run(
            &mut s,
            "set_wall",
            json!({"wall": 8, "join_start": "disallow"}),
        );
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert_eq!(ifc.matches("=IFCRELCONNECTSPATHELEMENTS(").count(), 3);
        let line = ifc
            .lines()
            .find(|l| l.contains(&format!("IFCRELCONNECTSPATHELEMENTS('{}'", ifc_guid(row.0))))
            .expect("the row's connection");
        // Wall 6 (first) relates at its start; wall 5 is related at its end.
        assert!(line.ends_with(".ATEND.,.ATSTART.);"), "{line}");
        assert_eq!(ifc, export_ifc(s.doc(), None).unwrap(), "deterministic");
    }

    #[test]
    fn strings_are_escaped() {
        assert_eq!(s("it's"), "'it''s'");
        assert_eq!(s("Tầng"), "'T\\X2\\1EA7\\X0\\ng'");
        assert_eq!(f(3.0), "3.");
        assert_eq!(f(-0.0), "0.");
        assert_eq!(f(1e-20), "0.");
    }

    #[test]
    fn house_exports_spatial_structure_and_elements() {
        let s = house();
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert!(ifc.starts_with("ISO-10303-21;"));
        assert!(ifc.contains("FILE_SCHEMA(('IFC4'))"));
        assert_eq!(ifc.matches("=IFCBUILDINGSTOREY(").count(), 2);
        assert_eq!(ifc.matches("=IFCWALL(").count(), 4);
        assert_eq!(ifc.matches("=IFCSLAB(").count(), 1);
        assert_eq!(ifc.matches("=IFCDOOR(").count(), 1);
        assert_eq!(ifc.matches("=IFCWINDOW(").count(), 1);
        assert_eq!(ifc.matches("=IFCOPENINGELEMENT(").count(), 2);
        assert_eq!(ifc.matches("=IFCRELVOIDSELEMENT(").count(), 2);
        assert_eq!(ifc.matches("=IFCRELFILLSELEMENT(").count(), 2);
        assert_eq!(ifc.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
        assert!(ifc.contains("Qto_WallBaseQuantities"));
        assert!(ifc.contains("IFCMATERIAL('G\\X2\\1EA1\\X0\\ch'"));
        // Four L corners: one path connection each, end to start.
        assert_eq!(ifc.matches("=IFCRELCONNECTSPATHELEMENTS(").count(), 4);
        assert_eq!(
            ifc.matches(".ATSTART.,.ATEND.)").count() + ifc.matches(".ATEND.,.ATSTART.)").count(),
            4
        );
        if let Ok(path) = std::env::var("FERRO_IFC_OUT") {
            std::fs::write(path, &ifc).unwrap();
        }
        // Re-export is identical (deterministic ids).
        assert_eq!(ifc, export_ifc(s.doc(), None).unwrap());
        // Every reference points at an existing entity.
        let n = ifc.matches("\n#").count();
        for cap in ifc.split('#').skip(1) {
            let num: String = cap.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(i) = num.parse::<usize>() {
                assert!(i >= 1 && i <= n, "dangling #{i}");
            }
        }
    }

    #[test]
    fn material_data_becomes_property_sets() {
        let s = house();
        let plain = export_ifc(s.doc(), None).unwrap();
        assert!(
            !plain.contains("IFCMATERIALPROPERTIES"),
            "no data, no psets"
        );
        assert!(!plain.contains("IFCDERIVEDUNIT("));

        let mut s = house();
        s.execute(
            AnyCommand::from_tool(
                "set_material",
                &json!({"material": 3,
                    "thermal": {"conductivity_w_mk": 0.77, "specific_heat_j_kgk": 840},
                    "physical": {"density_kg_m3": 1800, "youngs_modulus_pa": 5e9, "poisson_ratio": 0.2},
                    "environmental": {"declared_unit": "kg", "gwp_a1_a3": 0.24, "epd_source": "EPD-1"},
                    "cost": {"unit_price": 1500000, "currency": "VND", "unit": "m3"}}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let ifc = export_ifc(s.doc(), None).unwrap();
        for needle in [
            "IFCMATERIALPROPERTIES('Pset_MaterialCommon'",
            "IFCMATERIALPROPERTIES('Pset_MaterialThermal'",
            "IFCMATERIALPROPERTIES('Pset_MaterialMechanical'",
            "IFCMATERIALPROPERTIES('Pset_FerroMaterial'",
            "'MassDensity',$,IFCMASSDENSITYMEASURE(1800.)",
            "'ThermalConductivity',$,IFCTHERMALCONDUCTIVITYMEASURE(0.77)",
            "'YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(5000000000.)",
            "'GWP_A1_A3',$,IFCREAL(0.24)",
            "'Currency',$,IFCLABEL('VND')",
            ".MASSDENSITYUNIT.",
            ".THERMALCONDUCTANCEUNIT.",
        ] {
            assert!(ifc.contains(needle), "missing {needle}");
        }
        // The finish layers of the wall type have no material, so no
        // U-value is claimed for it.
        assert!(!ifc.contains("ThermalTransmittance"));
        let n = ifc.matches("\n#").count();
        for cap in ifc.split('#').skip(1) {
            let num: String = cap.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(i) = num.parse::<usize>() {
                assert!(i >= 1 && i <= n, "dangling #{i}");
            }
        }
    }

    #[test]
    fn complete_wall_type_gets_thermal_transmittance() {
        let mut s = Session::new(Document::new("U"), Box::new(SequentialIds::new(1)));
        for (name, args) in [
            (
                "create_material",
                json!({"name": "Brick", "color": "#b5533c", "thermal": {"conductivity_w_mk": 0.77}}),
            ),
            (
                "create_wall_type",
                json!({"name": "Brick 200", "thickness": 200, "material": 1}),
            ),
        ] {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        let ifc = export_ifc(s.doc(), None).unwrap();
        // U = 1 / (0.13 + 0.2/0.77 + 0.04) = 2.3172...
        let at = ifc
            .find("IFCTHERMALTRANSMITTANCEMEASURE(")
            .expect("thermal transmittance");
        let rest = &ifc[at + "IFCTHERMALTRANSMITTANCEMEASURE(".len()..];
        let v: f64 = rest[..rest.find(')').unwrap()].parse().unwrap();
        assert!((v - 1.0 / (0.13 + 0.2 / 0.77 + 0.04)).abs() < 1e-9);
        assert!(ifc.contains("'Pset_WallCommon'"));
        assert!(ifc.contains(".THERMALTRANSMITTANCEUNIT."));
    }

    /// ADR 0019 §10: segments and fittings by class, ports nested in their
    /// elements and connected by rows, a system grouping its members; the
    /// export is repeatable and port GlobalIds survive unrelated edits.
    #[test]
    fn ifc_mep_segments_fittings_ports_and_systems() {
        let mut s = house();
        let st = exec(
            &mut s,
            "create_mep_system_type",
            json!({"name": "Cold water", "classification": "domestic_cold_water"}),
        );
        let run = s
            .execute(
                AnyCommand::from_tool(
                    "create_pipe",
                    &json!({"points": [{"x": 0, "y": 20000, "z": 2500}, {"x": 3000, "y": 20000, "z": 2500}, {"x": 3000, "y": 23000, "z": 2500}],
                        "system_type": st}),
                )
                .unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        let pipe = run.output["curves"][0].clone();
        exec(
            &mut s,
            "create_mep_system",
            json!({"system_type": st, "elements": [pipe]}),
        );
        let text = export_ifc(s.doc(), None).unwrap();
        assert!(text.contains("IFCPIPESEGMENT(") && text.contains(".RIGIDSEGMENT."));
        assert!(text.contains("IFCPIPEFITTING(") && text.contains(".BEND."));
        assert_eq!(text.matches("IFCDISTRIBUTIONPORT(").count(), 6);
        assert_eq!(text.matches("IFCRELCONNECTSPORTS(").count(), 2);
        assert!(text.contains("IFCDISTRIBUTIONSYSTEM(") && text.contains(".DOMESTICCOLDWATER."));
        assert!(
            text.contains("IFCRELASSIGNSTOGROUP(") && text.contains("IFCRELSERVICESBUILDINGS(")
        );
        assert!(text.contains("'Qto_PipeSegmentBaseQuantities'"));
        assert_eq!(export_ifc(s.doc(), None).unwrap(), text, "repeatable");
        let ports = |t: &str| -> Vec<String> {
            t.lines()
                .filter(|l| l.contains("IFCDISTRIBUTIONPORT("))
                .map(|l| l.split('\'').nth(1).unwrap_or_default().to_string())
                .collect()
        };
        let before = ports(&text);
        exec(
            &mut s,
            "create_box",
            json!({"origin": {"x": 90000, "y": 0, "z": 0}, "width": 500, "depth": 500, "height": 500}),
        );
        assert_eq!(ports(&export_ifc(s.doc(), None).unwrap()), before);
    }

    #[test]
    fn project_parameters_go_to_their_group_property_sets() {
        let plain = export_ifc(house().doc(), None).unwrap();
        let mut s = house();
        for (key, data_type, group, binding) in [
            ("acme.phase.stage", json!("text"), "phasing", "instance"),
            (
                "acme.build.crew",
                json!("integer"),
                "construction",
                "instance",
            ),
            ("acme.look.hidden", json!("bool"), "graphics", "instance"),
            ("acme.note.font", json!("text"), "text", "instance"),
            (
                "acme.mep.airflow",
                json!({"quantity": "flow"}),
                "mep",
                "instance",
            ),
            (
                "acme.cost.area",
                json!({"quantity": "area"}),
                "data",
                "type",
            ),
        ] {
            exec(
                &mut s,
                "set_parameter_definition",
                json!({"key": key, "data_type": data_type, "group": group, "binding": binding}),
            );
        }
        exec(
            &mut s,
            "set_parameter_definition",
            json!({"key": "acme.fire.rating", "data_type": "text", "group": "identity_data",
                   "ifc": {"property_set": "Pset_WallCommon", "property": "FireRating"}}),
        );
        for (element, key, value) in [
            (
                5,
                "acme.phase.stage",
                json!({"type": "text", "value": "Stage 2"}),
            ),
            (5, "acme.build.crew", json!({"type": "integer", "value": 4})),
            (
                5,
                "acme.look.hidden",
                json!({"type": "bool", "value": true}),
            ),
            (
                5,
                "acme.note.font",
                json!({"type": "text", "value": "Arial"}),
            ),
            (
                5,
                "acme.mep.airflow",
                json!({"type": "quantity", "value": {"spec": "flow", "value": 0.25}}),
            ),
            (
                5,
                "acme.fire.rating",
                json!({"type": "text", "value": "REI 60"}),
            ),
            (
                4,
                "acme.cost.area",
                json!({"type": "quantity", "value": {"spec": "area", "value": 2.5e6}}),
            ),
            // A key without a definition is not exported.
            (
                5,
                "acme.misc.free",
                json!({"type": "text", "value": "free"}),
            ),
        ] {
            exec(
                &mut s,
                "set_parameter",
                json!({"element": element, "key": key, "value": value}),
            );
        }
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert_eq!(ifc, export_ifc(s.doc(), None).unwrap(), "deterministic");
        let wall = s.doc().get(ElementId(5)).unwrap().uid;
        let set_guid = |name: &str| s_guid(&format!("parampset:{wall}:{name}"));
        for (set, prop) in [
            ("Phasing", "'acme.phase.stage',$,IFCTEXT('Stage 2'),$"),
            ("Construction", "'acme.build.crew',$,IFCINTEGER(4),$"),
            ("Graphics", "'acme.look.hidden',$,IFCBOOLEAN(.T.),$"),
            ("Text", "'acme.note.font',$,IFCTEXT('Arial'),$"),
            (
                "Mechanical",
                "'acme.mep.airflow',$,IFCVOLUMETRICFLOWRATEMEASURE(0.25),$",
            ),
            ("Pset_WallCommon", "'FireRating',$,IFCTEXT('REI 60'),$"),
        ] {
            assert!(ifc.contains(prop), "{prop}");
            assert!(
                ifc.contains(&format!("IFCPROPERTYSET({},$,'{set}',", set_guid(set))),
                "{set}"
            );
        }
        // Type values go on the type (m² in the file), others nowhere.
        assert!(ifc.contains("'acme.cost.area',$,IFCAREAMEASURE(2.5),$"));
        let ents = entities(&ifc);
        let other = ents
            .iter()
            .find(|(_, e)| e.starts_with("IFCPROPERTYSET(") && e.contains(",$,'Other',$,"))
            .map(|(id, _)| *id)
            .unwrap();
        let wall_type = ents
            .values()
            .find(|e| e.starts_with("IFCWALLTYPE("))
            .unwrap();
        assert!(refs(wall_type).contains(&other), "{wall_type}");
        assert!(!ifc.contains("acme.misc.free"));
        // SI units come with the parameters; without them the file is as before.
        assert!(ifc.contains("IFCDERIVEDUNIT("));
        assert!(!plain.contains("IFCDERIVEDUNIT(") && !plain.contains("'Phasing'"));
    }

    #[test]
    fn work_planes_are_not_exported() {
        let plain = export_ifc(house().doc(), None).unwrap();
        let mut s = house();
        let view = exec(
            &mut s,
            "create_view",
            json!({"name": "WP", "view_type": "plan_view", "level": 1}),
        );
        let wp = exec(
            &mut s,
            "create_work_plane",
            json!({"host": {"level": 1}, "offset": 900, "name": "Shelf", "view": view}),
        );
        let wp: ElementId = serde_json::from_value(wp).unwrap();
        let uid = s.doc().get(wp).unwrap().uid;
        let ifc = export_ifc(s.doc(), None).unwrap();
        assert!(!ifc.contains("IFCVIRTUALELEMENT") && !ifc.contains("'Shelf'"));
        assert!(!ifc.contains(&ifc_guid(uid.0)));
        assert_eq!(entities(&ifc).len(), entities(&plain).len());
    }

    fn s_guid(name: &str) -> String {
        s(&derived(name))
    }
}
