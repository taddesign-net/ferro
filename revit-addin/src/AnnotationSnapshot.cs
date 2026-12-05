// Reads Revit annotation into the snapshot's `annotation` block (ADR 0016
// §7): text notes and their types, dimensions with the Ferro anchor of each
// reference, tags and room tags, and the views that own them. Lengths in
// feet. Nothing is filtered here: ferro-revit decides and reports.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using Autodesk.Revit.DB;
using Autodesk.Revit.DB.Architecture;

namespace Ferro.Revit
{
    internal static class AnnotationSnapshot
    {
        private static JsonArray P(XYZ p) => new() { p.X, p.Y, p.Z };

        private static JsonNode? Uid(Element e) => Tags.Uid(e) is { } u ? JsonValue.Create(u) : null;

        private static string Arrowhead(Document doc, ElementId id)
        {
            if (doc.GetElement(id) is not ElementType t) return "none";
            if (t.Name.Contains("Dot", StringComparison.OrdinalIgnoreCase)) return "dot";
            if (t.Name.Contains("Diagonal", StringComparison.OrdinalIgnoreCase) || t.Name.Contains("Tick", StringComparison.OrdinalIgnoreCase)) return "tick";
            return "arrow";
        }

        private static JsonObject TextNoteType(Document doc, TextNoteType t) => new()
        {
            ["unique_id"] = t.UniqueId,
            ["ferro_uid"] = Uid(t),
            ["name"] = t.Name,
            ["font"] = t.get_Parameter(BuiltInParameter.TEXT_FONT)?.AsString() ?? "",
            ["size"] = t.get_Parameter(BuiltInParameter.TEXT_SIZE)?.AsDouble() ?? 0.0,
            ["bold"] = t.get_Parameter(BuiltInParameter.TEXT_STYLE_BOLD)?.AsInteger() == 1,
            ["italic"] = t.get_Parameter(BuiltInParameter.TEXT_STYLE_ITALIC)?.AsInteger() == 1,
            ["underline"] = t.get_Parameter(BuiltInParameter.TEXT_STYLE_UNDERLINE)?.AsInteger() == 1,
            ["arrowhead"] = Arrowhead(doc, t.get_Parameter(BuiltInParameter.LEADER_ARROWHEAD)?.AsElementId() ?? ElementId.InvalidElementId),
            ["background"] = t.get_Parameter(BuiltInParameter.TEXT_BACKGROUND)?.AsInteger() == 0 ? "opaque" : "transparent",
        };

        /// <summary>The Ferro anchor of a dimension reference: wall side
        /// faces by their normal against `Wall.Orientation` (exterior),
        /// family instance references as `revit_plan` sends them, grids as
        /// `datum`; empty when Ferro has none.</summary>
        private static string Anchor(Document doc, Element e, Reference r)
        {
            switch (e)
            {
                case Wall w:
                    if (e.GetGeometryObjectFromReference(r) is not PlanarFace f) return "";
                    var dot = f.FaceNormal.DotProduct(w.Orientation);
                    return dot > 0.999 ? "face_exterior" : dot < -0.999 ? "face_interior" : "";
                case FamilyInstance fi:
                    var rep = r.ConvertToStableRepresentation(doc);
                    bool Is(FamilyInstanceReferenceType t) =>
                        fi.GetReferences(t).Any(x => x.ConvertToStableRepresentation(doc) == rep);
                    if (Is(FamilyInstanceReferenceType.CenterLeftRight)) return "center";
                    if (Is(FamilyInstanceReferenceType.Left)) return "edge_left";
                    if (Is(FamilyInstanceReferenceType.Right)) return "edge_right";
                    return "";
                case Grid:
                    return "datum";
                default:
                    return "";
            }
        }

        private static string Shape(Dimension d) =>
            d is SpotDimension ? "spot" : d.DimensionShape.ToString().ToLowerInvariant();

        /// <summary>The `annotation` block of the snapshot.</summary>
        public static JsonObject Read(Document doc)
        {
            var views = new Dictionary<ElementId, JsonObject>();
            string ViewOf(Element e)
            {
                if (doc.GetElement(e.OwnerViewId) is not View v) return "";
                if (!views.ContainsKey(v.Id))
                {
                    var plan = v is ViewPlan vp && v.ViewType == ViewType.FloorPlan ? vp : null;
                    var j = new JsonObject
                    {
                        ["unique_id"] = v.UniqueId,
                        ["name"] = v.Name,
                        ["kind"] = plan != null ? "plan" : v.ViewType.ToString().ToLowerInvariant(),
                        ["scale"] = Math.Max(1, v.Scale),
                    };
                    if (plan?.GenLevel != null) j["level_unique_id"] = plan.GenLevel.UniqueId;
                    views[v.Id] = j;
                }
                return v.UniqueId;
            }

            var types = new Dictionary<ElementId, JsonObject>();
            var notes = new JsonArray();
            foreach (var n in new FilteredElementCollector(doc).OfClass(typeof(TextNote)).Cast<TextNote>())
            {
                var type = n.TextNoteType;
                if (!types.ContainsKey(type.Id)) types[type.Id] = TextNoteType(doc, type);
                var ft = n.GetFormattedText();
                var leaders = new JsonArray();
                foreach (var l in n.GetLeaders())
                {
                    var lj = new JsonObject { ["end"] = P(l.End) };
                    if (l.Elbow != null) lj["elbow"] = P(l.Elbow);
                    leaders.Add(lj);
                }
                var j = new JsonObject
                {
                    ["unique_id"] = n.UniqueId,
                    ["ferro_uid"] = Uid(n),
                    ["view_unique_id"] = ViewOf(n),
                    ["type_unique_id"] = type.UniqueId,
                    ["position"] = P(n.Coord),
                    ["width"] = n.Width,
                    ["text"] = n.Text.TrimEnd('\r', '\n'),
                    ["all_caps"] = ft.GetAllCapsStatus() == FormatStatus.All,
                    ["bold"] = ft.GetBoldStatus() == FormatStatus.All,
                    ["italic"] = ft.GetItalicStatus() == FormatStatus.All,
                    ["underline"] = ft.GetUnderlineStatus() == FormatStatus.All,
                    ["horizontal"] = n.HorizontalAlignment switch
                    {
                        HorizontalTextAlignment.Center => "center",
                        HorizontalTextAlignment.Right => "right",
                        _ => "left",
                    },
                    ["vertical"] = n.VerticalAlignment switch
                    {
                        VerticalTextAlignment.Middle => "middle",
                        VerticalTextAlignment.Bottom => "bottom",
                        _ => "top",
                    },
                    ["rotation"] = Math.Atan2(n.BaseDirection.Y, n.BaseDirection.X),
                    ["leaders"] = leaders,
                    ["pinned"] = n.Pinned,
                };
                if (Tags.Text(n) is var (content, textCase))
                {
                    j["content"] = content;
                    j["case"] = textCase;
                }
                notes.Add(j);
            }

            var dims = new JsonArray();
            foreach (var d in new FilteredElementCollector(doc).OfClass(typeof(Dimension)).Cast<Dimension>())
            {
                var refs = new JsonArray();
                foreach (Reference r in d.References)
                {
                    var e = doc.GetElement(r.ElementId);
                    refs.Add(new JsonObject
                    {
                        ["element_unique_id"] = e?.UniqueId ?? "",
                        ["anchor"] = e == null ? "" : Anchor(doc, e, r),
                    });
                }
                var line = new JsonArray();
                if (d.Curve is Line l)
                {
                    line.Add(P(l.Origin));
                    line.Add(P(l.Origin + l.Direction));
                }
                else
                {
                    // No straight line (arc length, angular): the shape says why.
                    line.Add(P(XYZ.Zero));
                    line.Add(P(XYZ.Zero));
                }
                var first = d.NumberOfSegments > 0 ? d.Segments.get_Item(0) : null;
                var j = new JsonObject
                {
                    ["unique_id"] = d.UniqueId,
                    ["ferro_uid"] = Uid(d),
                    ["view_unique_id"] = ViewOf(d),
                    ["shape"] = Shape(d),
                    ["line"] = line,
                    ["references"] = refs,
                    ["prefix"] = (first?.Prefix ?? d.Prefix) ?? "",
                    ["suffix"] = (first?.Suffix ?? d.Suffix) ?? "",
                    ["pinned"] = d.Pinned,
                };
                var over = first?.ValueOverride ?? d.ValueOverride;
                if (!string.IsNullOrEmpty(over)) j["text_override"] = over;
                dims.Add(j);
            }

            var tags = new JsonArray();
            foreach (var t in new FilteredElementCollector(doc).OfClass(typeof(IndependentTag)).Cast<IndependentTag>())
            {
                var tagged = t.GetTaggedLocalElementIds().Select(doc.GetElement).FirstOrDefault(x => x != null);
                var j = new JsonObject
                {
                    ["unique_id"] = t.UniqueId,
                    ["ferro_uid"] = Uid(t),
                    ["view_unique_id"] = ViewOf(t),
                    ["tagged_unique_id"] = tagged?.UniqueId,
                    ["head"] = P(t.TagHeadPosition),
                    ["leader"] = t.HasLeader,
                    ["vertical"] = t.TagOrientation == TagOrientation.Vertical,
                    ["pinned"] = t.Pinned,
                };
                var reference = t.GetTaggedReferences().FirstOrDefault();
                if (t.HasLeader && t.LeaderEndCondition == LeaderEndCondition.Free && reference != null)
                {
                    j["end"] = P(t.GetLeaderEnd(reference));
                    if (t.HasLeaderElbow(reference)) j["elbow"] = P(t.GetLeaderElbow(reference));
                }
                tags.Add(j);
            }
            foreach (var t in new FilteredElementCollector(doc).OfClass(typeof(SpatialElementTag)).OfType<RoomTag>())
            {
                tags.Add(new JsonObject
                {
                    ["unique_id"] = t.UniqueId,
                    ["ferro_uid"] = Uid(t),
                    ["view_unique_id"] = ViewOf(t),
                    ["tagged_unique_id"] = t.Room?.UniqueId,
                    ["head"] = P(t.TagHeadPosition),
                    ["leader"] = t.HasLeader,
                    ["pinned"] = t.Pinned,
                });
            }

            return new JsonObject
            {
                ["views"] = new JsonArray(views.Values.Select(v => (JsonNode)v).ToArray()),
                ["text_note_types"] = new JsonArray(types.Values.Select(v => (JsonNode)v).ToArray()),
                ["text_notes"] = notes,
                ["dimensions"] = dims,
                ["tags"] = tags,
            };
        }
    }
}
