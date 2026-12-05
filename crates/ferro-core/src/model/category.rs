use serde::{Deserialize, Serialize};

/// Fixed classification of elements (D-14, D-40). Adding a category is a spec
/// change. Each maps to a Revit `BuiltInCategory` and an IFC4 class.
///
/// Variants without a body yet are reserved so classification of Forms
/// (D-12) already works and the mapping is fixed. New variants go at the
/// end: the order is the sort order of categories in reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Levels,
    Grids,
    ReferencePlanes,
    Forms,
    Walls,
    Floors,
    Roofs,
    Ceilings,
    Columns,
    Doors,
    Windows,
    Stairs,
    Railings,
    Rooms,
    Furniture,
    GenericModels,
    Materials,
    /// Construction stages (ADR 0006). Not IFC products: a phase maps to
    /// `Pset_*Common.Status` on the exported elements.
    Phases,
    /// Views (D-33, M5-22): `View3D`, `PlanView`, `SectionView`. Not IFC
    /// products and not exported.
    Views,
    /// Option sets and design options (ADR 0006). Not IFC products: the
    /// export writes one combination.
    DesignOptions,
    /// Load-bearing columns (ADR 0015 §2, wave A).
    StructuralColumns,
    /// Beams and braces (ADR 0015 §2, wave A).
    StructuralFraming,
    /// Lines that bound rooms without a wall (ADR 0015 §2, wave A). Not
    /// exported to IFC.
    RoomSeparationLines,
    /// Model lines: `ModelCurve` elements (ADR 0014 §4.1). Not exported to
    /// IFC by default.
    ModelLines,
    /// Text notes (ADR 0016 §1). Annotation: no solid, no phases.
    TextNotes,
    /// Dimensions (ADR 0003, ADR 0016 §1). Annotation: no solid, no phases.
    Dimensions,
    /// Tags of other elements (ADR 0016 §1). Annotation: no solid, no
    /// phases; exported to IFC only when asked.
    AnnotationTags,
    /// Footings and foundation slabs (ADR 0015 §2, wave B; added with the
    /// structure package, WP4). A body refines the IFC class by its kind
    /// (ADR 0015 §3).
    StructuralFoundation,
    /// Pipes (ADR 0019 §2): MEP curves.
    PipeCurves,
    /// Flex pipes (ADR 0019 §2): MEP curves.
    FlexPipeCurves,
    /// Pipe fittings (ADR 0019 §2): loadable, with a part type.
    PipeFittings,
    /// Pipe accessories such as valves (ADR 0019 §2): loadable.
    PipeAccessories,
    /// Ducts (ADR 0019 §2): MEP curves.
    DuctCurves,
    /// Flex ducts (ADR 0019 §2): MEP curves.
    FlexDuctCurves,
    /// Duct fittings (ADR 0019 §2): loadable, with a part type.
    DuctFittings,
    /// Duct accessories such as dampers (ADR 0019 §2): loadable.
    DuctAccessories,
    /// Air terminals (ADR 0019 §2): loadable.
    AirTerminals,
    /// Cable trays (ADR 0019 §2): MEP curves.
    CableTrays,
    /// Cable tray fittings (ADR 0019 §2): loadable, with a part type.
    CableTrayFittings,
    /// Conduits (ADR 0019 §2): MEP curves.
    Conduits,
    /// Conduit fittings (ADR 0019 §2): loadable, with a part type.
    ConduitFittings,
    /// Sprinklers (ADR 0019 §2): loadable.
    Sprinklers,
    /// Piping systems and their types (ADR 0019 §6). Groups, not products.
    PipingSystems,
    /// Duct systems and their types (ADR 0019 §6). Groups, not products.
    DuctSystems,
    /// Electrical systems and their types (ADR 0019 §6). Groups, not products.
    ElectricalSystems,
    /// User worksets (ADR 0020 §2.1). Not IFC products: a workset is
    /// exported as an `IfcGroup` of its elements; Revit has no category
    /// for them (`WorksetTable`).
    Worksets,
    /// Cabinets, counters and built-in storage (ADR 0015 §2, wave C):
    /// loadable families placed with `place_family_instance`.
    Casework,
    /// Work planes (ADR 0037): the plane Revit-classic methods draw on in a
    /// view. Revit has no user category (the `SketchPlane` class); not
    /// exported to IFC and not drawn.
    WorkPlanes,
    /// Sinks, toilets, basins and showers (ADR 0015 §2): loadable families.
    PlumbingFixtures,
    /// Site furniture and objects such as benches and bollards (ADR 0015
    /// §2): loadable families.
    Site,
    /// Parking spaces and their markings (ADR 0015 §2): loadable families.
    Parking,
    /// Trees, shrubs and other plants (ADR 0015 §2): loadable families.
    Planting,
    /// Air handlers, fan coils, pumps and other mechanical plant (ADR 0015
    /// §2): loadable families that may carry connectors (ADR 0019 §4).
    MechanicalEquipment,
    /// Luminaires (ADR 0015 §2): loadable families that may carry
    /// connectors (ADR 0019 §4).
    LightingFixtures,
    /// Panel boards, switchboards and transformers (ADR 0015 §2): loadable
    /// families that may carry connectors (ADR 0019 §4).
    ElectricalEquipment,
}

impl Category {
    pub const ALL: [Category; 55] = [
        Category::Levels,
        Category::Grids,
        Category::ReferencePlanes,
        Category::Forms,
        Category::Walls,
        Category::Floors,
        Category::Roofs,
        Category::Ceilings,
        Category::Columns,
        Category::Doors,
        Category::Windows,
        Category::Stairs,
        Category::Railings,
        Category::Rooms,
        Category::Furniture,
        Category::GenericModels,
        Category::Materials,
        Category::Phases,
        Category::Views,
        Category::DesignOptions,
        Category::StructuralColumns,
        Category::StructuralFraming,
        Category::RoomSeparationLines,
        Category::ModelLines,
        Category::TextNotes,
        Category::Dimensions,
        Category::AnnotationTags,
        Category::StructuralFoundation,
        Category::PipeCurves,
        Category::FlexPipeCurves,
        Category::PipeFittings,
        Category::PipeAccessories,
        Category::DuctCurves,
        Category::FlexDuctCurves,
        Category::DuctFittings,
        Category::DuctAccessories,
        Category::AirTerminals,
        Category::CableTrays,
        Category::CableTrayFittings,
        Category::Conduits,
        Category::ConduitFittings,
        Category::Sprinklers,
        Category::PipingSystems,
        Category::DuctSystems,
        Category::ElectricalSystems,
        Category::Worksets,
        Category::Casework,
        Category::WorkPlanes,
        Category::PlumbingFixtures,
        Category::Site,
        Category::Parking,
        Category::Planting,
        Category::MechanicalEquipment,
        Category::LightingFixtures,
        Category::ElectricalEquipment,
    ];

    /// Revit `BuiltInCategory` name. For `AnnotationTags` it is the
    /// fallback `OST_MultiCategoryTags`; the Revit plan picks
    /// `OST_<Target>Tags` from the tagged element (ADR 0016 §1).
    pub fn revit_builtin(&self) -> &'static str {
        match self {
            Category::Levels => "OST_Levels",
            Category::Grids => "OST_Grids",
            Category::ReferencePlanes => "OST_CLines",
            Category::Forms => "OST_Mass",
            Category::Walls => "OST_Walls",
            Category::Floors => "OST_Floors",
            Category::Roofs => "OST_Roofs",
            Category::Ceilings => "OST_Ceilings",
            Category::Columns => "OST_Columns",
            Category::Doors => "OST_Doors",
            Category::Windows => "OST_Windows",
            Category::Stairs => "OST_Stairs",
            Category::Railings => "OST_StairsRailing",
            Category::Rooms => "OST_Rooms",
            Category::Furniture => "OST_Furniture",
            Category::GenericModels => "OST_GenericModel",
            Category::Materials => "OST_Materials",
            Category::Phases => "OST_Phases",
            Category::Views => "OST_Views",
            Category::DesignOptions => "OST_DesignOptions",
            Category::StructuralColumns => "OST_StructuralColumns",
            Category::StructuralFraming => "OST_StructuralFraming",
            Category::RoomSeparationLines => "OST_RoomSeparationLines",
            Category::ModelLines => "OST_Lines",
            Category::TextNotes => "OST_TextNotes",
            Category::Dimensions => "OST_Dimensions",
            Category::AnnotationTags => "OST_MultiCategoryTags",
            Category::StructuralFoundation => "OST_StructuralFoundation",
            Category::PipeCurves => "OST_PipeCurves",
            Category::FlexPipeCurves => "OST_FlexPipeCurves",
            Category::PipeFittings => "OST_PipeFitting",
            Category::PipeAccessories => "OST_PipeAccessory",
            Category::DuctCurves => "OST_DuctCurves",
            Category::FlexDuctCurves => "OST_FlexDuctCurves",
            Category::DuctFittings => "OST_DuctFitting",
            Category::DuctAccessories => "OST_DuctAccessory",
            Category::AirTerminals => "OST_DuctTerminal",
            Category::CableTrays => "OST_CableTray",
            Category::CableTrayFittings => "OST_CableTrayFitting",
            Category::Conduits => "OST_Conduit",
            Category::ConduitFittings => "OST_ConduitFitting",
            Category::Sprinklers => "OST_Sprinklers",
            Category::PipingSystems => "OST_PipingSystem",
            Category::DuctSystems => "OST_DuctSystem",
            Category::ElectricalSystems => "OST_ElectricalCircuit",
            Category::Worksets => "WorksetTable",
            Category::Casework => "OST_Casework",
            Category::WorkPlanes => "SketchPlane",
            Category::PlumbingFixtures => "OST_PlumbingFixtures",
            Category::Site => "OST_Site",
            Category::Parking => "OST_Parking",
            Category::Planting => "OST_Planting",
            Category::MechanicalEquipment => "OST_MechanicalEquipment",
            Category::LightingFixtures => "OST_LightingFixtures",
            Category::ElectricalEquipment => "OST_ElectricalEquipment",
        }
    }

    /// IFC4 entity class (the default; a body may refine it, ADR 0015 §3).
    pub fn ifc_class(&self) -> &'static str {
        match self {
            Category::Levels => "IfcBuildingStorey",
            Category::Grids => "IfcGrid",
            Category::ReferencePlanes => "IfcVirtualElement",
            Category::Forms => "IfcBuildingElementProxy",
            Category::Walls => "IfcWall",
            Category::Floors => "IfcSlab",
            Category::Roofs => "IfcRoof",
            Category::Ceilings => "IfcCovering",
            Category::Columns => "IfcColumn",
            Category::Doors => "IfcDoor",
            Category::Windows => "IfcWindow",
            Category::Stairs => "IfcStair",
            Category::Railings => "IfcRailing",
            Category::Rooms => "IfcSpace",
            Category::Furniture => "IfcFurniture",
            Category::GenericModels => "IfcBuildingElementProxy",
            Category::Materials => "IfcMaterial",
            // Not an IFC product: exported as `Pset_*Common.Status` values
            // (ADR 0006); `IfcWorkSchedule` is not used.
            Category::Phases => "IfcPropertySingleValue",
            // Not exported: views have no geometry and IFC4 has no view
            // product. `IfcAnnotation` is the nearest presentation class.
            Category::Views => "IfcAnnotation",
            // Not exported: IFC gets one combination (ADR 0006).
            Category::DesignOptions => "IfcGroup",
            Category::StructuralColumns => "IfcColumn",
            Category::StructuralFraming => "IfcBeam",
            Category::RoomSeparationLines => "IfcVirtualElement",
            Category::ModelLines => "IfcAnnotation",
            Category::TextNotes | Category::Dimensions | Category::AnnotationTags => {
                "IfcAnnotation"
            }
            Category::StructuralFoundation => "IfcFooting",
            Category::PipeCurves => "IfcPipeSegment",
            Category::FlexPipeCurves => "IfcPipeSegment",
            Category::PipeFittings => "IfcPipeFitting",
            Category::PipeAccessories => "IfcValve",
            Category::DuctCurves => "IfcDuctSegment",
            Category::FlexDuctCurves => "IfcDuctSegment",
            Category::DuctFittings => "IfcDuctFitting",
            Category::DuctAccessories => "IfcDamper",
            Category::AirTerminals => "IfcAirTerminal",
            Category::CableTrays => "IfcCableCarrierSegment",
            Category::CableTrayFittings => "IfcCableCarrierFitting",
            Category::Conduits => "IfcCableCarrierSegment",
            Category::ConduitFittings => "IfcCableCarrierFitting",
            Category::Sprinklers => "IfcFireSuppressionTerminal",
            Category::PipingSystems => "IfcDistributionSystem",
            Category::DuctSystems => "IfcDistributionSystem",
            Category::ElectricalSystems => "IfcDistributionCircuit",
            Category::Worksets => "IfcGroup",
            Category::Casework => "IfcFurniture",
            Category::WorkPlanes => "IfcVirtualElement",
            Category::PlumbingFixtures => "IfcSanitaryTerminal",
            Category::Site | Category::Parking => "IfcBuildingElementProxy",
            Category::Planting => "IfcGeographicElement",
            Category::MechanicalEquipment => "IfcUnitaryEquipment",
            Category::LightingFixtures => "IfcLightFixture",
            Category::ElectricalEquipment => "IfcElectricDistributionBoard",
        }
    }

    /// `true` when elements of this category export as IFC products by
    /// default. Not products: materials, phases, views, design options, MEP
    /// systems (groups, ADR 0019 §10); left
    /// out unless asked: room separation lines, model lines and annotation
    /// (ADR 0014 §4.1, ADR 0015 §2, ADR 0016 §7).
    pub fn ifc_product_by_default(&self) -> bool {
        !matches!(
            self,
            Category::Materials
                | Category::Phases
                | Category::Views
                | Category::DesignOptions
                | Category::RoomSeparationLines
                | Category::ModelLines
                | Category::PipingSystems
                | Category::DuctSystems
                | Category::ElectricalSystems
                | Category::Worksets
                | Category::WorkPlanes
        ) && !self.is_annotation()
    }

    /// Annotation categories (ADR 0016 §1): text notes, dimensions, tags.
    pub fn is_annotation(&self) -> bool {
        matches!(
            self,
            Category::TextNotes | Category::Dimensions | Category::AnnotationTags
        )
    }

    /// Datums: levels, grids and reference planes (ADR 0008 §4). New datums
    /// are created pinned while `ProjectSettings::auto_pin_datums` is on.
    pub fn is_datum(&self) -> bool {
        matches!(
            self,
            Category::Levels | Category::Grids | Category::ReferencePlanes
        )
    }

    /// Categories a `Form` may be classified as (D-12).
    pub fn classifiable_form(&self) -> bool {
        !matches!(
            self,
            Category::Levels
                | Category::Grids
                | Category::ReferencePlanes
                | Category::Rooms
                | Category::Materials
                | Category::Phases
                | Category::Views
                | Category::DesignOptions
                | Category::RoomSeparationLines
                | Category::ModelLines
                | Category::TextNotes
                | Category::Dimensions
                | Category::AnnotationTags
                | Category::PipingSystems
                | Category::DuctSystems
                | Category::ElectricalSystems
                | Category::Worksets
                | Category::WorkPlanes
        )
    }

    /// `true` for categories whose elements are drawn, so a view can hide
    /// them (ADR 0021 §3): not materials, phases, views, design options,
    /// MEP systems, worksets or work planes.
    pub fn is_hideable(&self) -> bool {
        !matches!(
            self,
            Category::Materials
                | Category::Phases
                | Category::Views
                | Category::DesignOptions
                | Category::PipingSystems
                | Category::DuctSystems
                | Category::ElectricalSystems
                | Category::Worksets
                | Category::WorkPlanes
        )
    }
}

impl std::fmt::Display for Category {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        write!(f, "{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::Category;
    use std::collections::BTreeSet;

    #[test]
    fn stable_strings_and_mappings_are_unique_and_named() {
        let strings: BTreeSet<String> = Category::ALL.iter().map(|c| c.to_string()).collect();
        assert_eq!(strings.len(), Category::ALL.len());
        for c in Category::ALL {
            let s = c.to_string();
            assert!(!s.is_empty() && s.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'));
            let back: Category = serde_json::from_value(serde_json::json!(s)).unwrap();
            assert_eq!(back, c);
            // No Revit category: `WorksetTable`, the `SketchPlane` class.
            if !matches!(c, Category::Worksets | Category::WorkPlanes) {
                assert!(c.revit_builtin().starts_with("OST_"), "{s}");
            }
            assert!(c.ifc_class().starts_with("Ifc"), "{s}");
        }
        let revit: BTreeSet<&str> = Category::ALL.iter().map(|c| c.revit_builtin()).collect();
        assert_eq!(revit.len(), Category::ALL.len(), "one Revit category each");
    }

    #[test]
    fn wave_one_categories_map_as_the_adrs_say() {
        let rows = [
            (
                Category::StructuralColumns,
                "structural_columns",
                "OST_StructuralColumns",
                "IfcColumn",
                true,
            ),
            (
                Category::StructuralFraming,
                "structural_framing",
                "OST_StructuralFraming",
                "IfcBeam",
                true,
            ),
            (
                Category::RoomSeparationLines,
                "room_separation_lines",
                "OST_RoomSeparationLines",
                "IfcVirtualElement",
                false,
            ),
            (
                Category::ModelLines,
                "model_lines",
                "OST_Lines",
                "IfcAnnotation",
                false,
            ),
            (
                Category::TextNotes,
                "text_notes",
                "OST_TextNotes",
                "IfcAnnotation",
                false,
            ),
            (
                Category::Dimensions,
                "dimensions",
                "OST_Dimensions",
                "IfcAnnotation",
                false,
            ),
            (
                Category::AnnotationTags,
                "annotation_tags",
                "OST_MultiCategoryTags",
                "IfcAnnotation",
                false,
            ),
            (
                Category::StructuralFoundation,
                "structural_foundation",
                "OST_StructuralFoundation",
                "IfcFooting",
                true,
            ),
        ];
        for (c, s, revit, ifc, form) in rows {
            assert_eq!(c.to_string(), s);
            assert_eq!(c.revit_builtin(), revit);
            assert_eq!(c.ifc_class(), ifc);
            assert_eq!(c.classifiable_form(), form, "{s}");
            assert_eq!(c.ifc_product_by_default(), form, "{s}");
        }
        assert!(Category::Dimensions.is_annotation());
        let c = Category::Casework;
        assert_eq!(c.to_string(), "casework");
        assert_eq!(c.revit_builtin(), "OST_Casework");
        assert_eq!(c.ifc_class(), "IfcFurniture");
        assert!(c.classifiable_form() && c.ifc_product_by_default() && c.is_hideable());
        let rows = [
            (
                Category::PlumbingFixtures,
                "plumbing_fixtures",
                "OST_PlumbingFixtures",
                "IfcSanitaryTerminal",
            ),
            (
                Category::Site,
                "site",
                "OST_Site",
                "IfcBuildingElementProxy",
            ),
            (
                Category::Parking,
                "parking",
                "OST_Parking",
                "IfcBuildingElementProxy",
            ),
            (
                Category::Planting,
                "planting",
                "OST_Planting",
                "IfcGeographicElement",
            ),
            (
                Category::MechanicalEquipment,
                "mechanical_equipment",
                "OST_MechanicalEquipment",
                "IfcUnitaryEquipment",
            ),
            (
                Category::LightingFixtures,
                "lighting_fixtures",
                "OST_LightingFixtures",
                "IfcLightFixture",
            ),
            (
                Category::ElectricalEquipment,
                "electrical_equipment",
                "OST_ElectricalEquipment",
                "IfcElectricDistributionBoard",
            ),
        ];
        for (c, key, revit, ifc) in rows {
            assert_eq!(c.to_string(), key);
            assert_eq!(
                serde_json::from_value::<Category>(serde_json::json!(key)).ok(),
                Some(c)
            );
            assert_eq!((c.revit_builtin(), c.ifc_class()), (revit, ifc), "{key}");
            assert!(c.classifiable_form() && c.ifc_product_by_default() && c.is_hideable());
        }
        assert_eq!(
            &Category::ALL[46..],
            [
                Category::Casework,
                Category::WorkPlanes,
                Category::PlumbingFixtures,
                Category::Site,
                Category::Parking,
                Category::Planting,
                Category::MechanicalEquipment,
                Category::LightingFixtures,
                Category::ElectricalEquipment
            ]
        );
        assert!(!Category::ModelLines.is_annotation());
        assert!(Category::Walls.ifc_product_by_default());
        assert!(!Category::Views.ifc_product_by_default());
    }
}
