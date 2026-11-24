//! Model layer (Foundation Spec ch. 3): the `Document` and its `Element`s.
//!
//! The document is an immutable, structurally shared tree (D-24): cloning is
//! O(1) and every committed transaction produces a new version. Mutation is
//! only possible through `ops::Transaction` (D-17); the mutating methods here
//! are crate-private.

pub mod bim;
mod category;
pub mod change;
pub mod cut;
pub mod design_option;
mod document;
mod element;
pub mod generate;
mod ids;
pub mod join;
pub mod material;
mod parameter;
mod parameter_definition;
pub mod phase;
pub mod phase_quantities;
pub mod project_settings;
mod relationship;
pub mod structure_quantities;
pub mod view;

// wave1 WP3 families
pub mod family;
pub mod family_instance;
pub mod family_type;
pub mod formula;
// wave1 WP4 structure and datums
pub mod beam;
pub mod column;
pub mod grid;
pub mod reference_plane;
// wave1 WP5 envelope
pub mod ceiling;
pub mod roof;
pub mod slab;
// wave1 WP6 circulation and rooms
pub mod railing;
pub mod room;
pub mod stair;
// wave1 WP7 annotation
pub mod annotation_tag;
pub mod dimension;
pub mod text_note;
// wave1 WP8 kernel and model curves
pub mod model_curve;

pub use category::Category;
pub use design_option::{Combination, DesignOption, OptionSet, OptionStatus};
pub use document::{Document, ProjectInfo, ProjectOrigins, EXTENT_LIMIT_MM};
pub use element::{Element, ElementBody, Form, GeometrySource, Level};
pub use ids::{ElementId, Uid};
pub use parameter::{keys, ParamValue};
pub use parameter_definition::{
    builtin_definition, builtin_definitions, IfcPropertyMapping, ParameterBinding,
    ParameterDataType, ParameterDefinition, ParameterGroup,
};
pub use phase::{Phase, PhaseStatus};
pub use phase_quantities::PhaseQuantities;
pub use relationship::{Relationship, RelationshipError, RelationshipKind};
pub use view::{
    DisplayStyle, PhaseFilter, PhaseGraphics, Projection, SectionPlane, View, ViewCamera,
    ViewRange, ViewType,
};

// wave1 WP3 families
pub use family::{Family, FamilyDefinition, FamilyHost, FamilyPackage};
pub use family_instance::{FamilyInstance, HostReference};
pub use family_type::FamilyType;
// wave1 WP4 structure and datums
pub use beam::{Beam, BeamType, BeamUsage, YJustification, ZJustification};
pub use column::{Column, ColumnSlant, ColumnType};
pub use grid::{Grid, GridExtent};
pub use reference_plane::{HalfSize, ReferencePlane};
// wave1 WP5 envelope
pub use ceiling::{Ceiling, CeilingType};
pub use roof::{Roof, RoofEdge, RoofShape, RoofType};
pub use slab::Slope;
// wave1 WP6 circulation and rooms
pub use railing::{Railing, RailingSide, RailingType};
pub use room::{Room, RoomSeparationLine};
pub use stair::{RunLocationLine, Stair, StairLanding, StairRun, StairType};
// wave1 WP7 annotation
pub use annotation_tag::{AnnotationTag, AnnotationTagType, TagFrame, TagLabelPart};
pub use dimension::{Dimension, DimensionKind, DimensionReference, DimensionType};
pub use text_note::{
    display_text, AnnotationScope, Leader, TextCase, TextFacing, TextFormat, TextNote,
    TextNoteType, TextSizeBasis,
};
// wave1 WP8 kernel and model curves
pub use model_curve::ModelCurve;
