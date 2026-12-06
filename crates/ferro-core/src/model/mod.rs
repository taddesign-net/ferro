//! Model layer (Foundation Spec ch. 3): the `Document` and its `Element`s.
//!
//! The document is an immutable, structurally shared tree (D-24): cloning is
//! O(1) and every committed transaction produces a new version. Mutation is
//! only possible through `ops::Transaction` (D-17); the mutating methods here
//! are crate-private.

pub mod bim;
mod category;
pub mod change;
mod curved_wall;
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
pub mod workset;

pub mod annotation_tag;
pub mod beam;
pub mod ceiling;
pub mod column;
pub mod dimension;
pub mod family;
pub mod family_instance;
pub mod family_type;
pub mod formula;
pub mod foundation;
pub mod grid;
pub mod mep;
pub mod model_curve;
pub mod opening;
pub mod railing;
pub mod reference_line;
pub mod reference_plane;
pub mod roof;
pub mod room;
pub mod slab;
pub mod stair;
pub mod text_note;
pub mod work_plane;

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
    CropRegion, DetailLevel, DisplayStyle, PhaseFilter, PhaseGraphics, Projection, SectionPlane,
    View, ViewCamera, ViewRange, ViewType,
};
pub use workset::{Workset, WorksetKind, WorksetRef, WorksetVisibility, WorksharingDisplay};

pub use annotation_tag::{AnnotationTag, AnnotationTagType, TagFrame, TagLabelPart};
pub use beam::{Beam, BeamType, BeamUsage, YJustification, ZJustification};
pub use ceiling::{Ceiling, CeilingType};
pub use column::{Column, ColumnSlant, ColumnType};
pub use dimension::{Dimension, DimensionKind, DimensionReference, DimensionType};
pub use family::{Family, FamilyDefinition, FamilyHost, FamilyPackage};
pub use family_instance::{FamilyInstance, HostReference};
pub use family_type::FamilyType;
pub use foundation::{Foundation, FoundationKind, FoundationType};
pub use grid::{Grid, GridExtent};
pub use model_curve::ModelCurve;
pub use railing::{Railing, RailingSide, RailingType};
pub use reference_line::{ReferenceLine, ReferencePoint};
pub use reference_plane::{HalfSize, ReferencePlane};
pub use roof::{Roof, RoofEdge, RoofShape, RoofType};
pub use room::{Room, RoomSeparationLine};
pub use slab::Slope;
pub use stair::{RunLocationLine, Stair, StairLanding, StairRun, StairType};
pub use text_note::{
    display_text, AnnotationScope, Leader, TextCase, TextFacing, TextFormat, TextNote,
    TextNoteType, TextSizeBasis,
};
