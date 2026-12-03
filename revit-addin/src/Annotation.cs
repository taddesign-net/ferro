// Annotation operations (ADR 0016 §7): text note types and notes, dimension
// types and dimensions, tags. Each goes to the plan view of its level; a
// changed note, dimension or tag is deleted and made again.

using System;
using System.Linq;
using System.Text.Json.Nodes;
using Autodesk.Revit.DB;

namespace Ferro.Revit
{
    internal sealed partial class Applier
    {
        private static bool Bool(JsonObject o, string k) => o[k] is JsonValue v && v.TryGetValue<bool>(out var b) && b;

        private ViewPlan PlanOf(JsonObject op, string what)
        {
            var level = Need<Level>(Str(op, "level_uid"), "level");
            return new FilteredElementCollector(_doc).OfClass(typeof(ViewPlan)).Cast<ViewPlan>()
                .FirstOrDefault(v => !v.IsTemplate && v.GenLevel != null && v.GenLevel.Id == level.Id)
                ?? throw new InvalidOperationException($"no plan view of level {level.Name} for this {what}");
        }

        private void Replace(JsonObject op)
        {
            var old = Existing(op);
            if (old == null) return;
            Unpin(old);
            _doc.Delete(old.Id);
        }

        /// <summary>An arrowhead type by its Ferro name (`arrow`, `dot`,
        /// `tick`); invalid for `none` or when the model has none.</summary>
        private ElementId Arrowhead(string name)
        {
            if (name == "none") return ElementId.InvalidElementId;
            var word = name switch { "dot" => "Dot", "tick" => "Diagonal", _ => "Arrow" };
            return new FilteredElementCollector(_doc).OfClass(typeof(ElementType)).Cast<ElementType>()
                .Where(t => t.FamilyName == "Arrowhead" && t.Name.Contains(word, StringComparison.OrdinalIgnoreCase))
                .Select(t => t.Id).FirstOrDefault() ?? ElementId.InvalidElementId;
        }

        private static void TextParams(Element t, JsonObject op)
        {
            var font = t.get_Parameter(BuiltInParameter.TEXT_FONT);
            if (font != null && !font.IsReadOnly && Str(op, "font").Length > 0) font.Set(Str(op, "font"));
            SetParam(t, BuiltInParameter.TEXT_SIZE, Num(op, "size"));
            SetParam(t, BuiltInParameter.TEXT_STYLE_BOLD, Bool(op, "bold") ? 1 : 0);
            SetParam(t, BuiltInParameter.TEXT_STYLE_ITALIC, Bool(op, "italic") ? 1 : 0);
            SetParam(t, BuiltInParameter.TEXT_STYLE_UNDERLINE, Bool(op, "underline") ? 1 : 0);
        }

        /// <summary>A duplicated `TextNoteType` with font, size, style,
        /// leader arrowhead and background.</summary>
        private void TextNoteTypeOp(JsonObject op)
        {
            var name = Str(op, "name");
            var t = Existing(op) as TextNoteType;
            var created = t == null;
            if (t == null)
            {
                var template = new FilteredElementCollector(_doc).OfClass(typeof(TextNoteType)).Cast<TextNoteType>().FirstOrDefault()
                    ?? throw new InvalidOperationException("no text note type to copy");
                t = (TextNoteType)template.Duplicate(UniqueName<TextNoteType>(name, null));
            }
            else if (t.Name != name)
            {
                t.Name = UniqueName<TextNoteType>(name, t);
            }
            TextParams(t, op);
            SetParam(t, BuiltInParameter.LEADER_ARROWHEAD, Arrowhead(Str(op, "arrowhead")));
            SetParam(t, BuiltInParameter.TEXT_BACKGROUND, Str(op, "background") == "opaque" ? 0 : 1);
            Tag(t, op, created);
        }

        /// <summary>`TextNote.Create` in the plan view of the level, with
        /// alignment, rotation, wrap width, leaders and whole-text format;
        /// the Ferro content and case are stored on it.</summary>
        private void TextNoteOp(JsonObject op)
        {
            var view = PlanOf(op, "text note");
            var type = Need<TextNoteType>(Str(op, "type_uid"), "text note type");
            Replace(op);
            var options = new TextNoteOptions(type.Id)
            {
                HorizontalAlignment = Str(op, "horizontal") switch
                {
                    "center" => HorizontalTextAlignment.Center,
                    "right" => HorizontalTextAlignment.Right,
                    _ => HorizontalTextAlignment.Left,
                },
                VerticalAlignment = Str(op, "vertical") switch
                {
                    "middle" => VerticalTextAlignment.Middle,
                    "bottom" => VerticalTextAlignment.Bottom,
                    _ => VerticalTextAlignment.Top,
                },
                Rotation = Num(op, "rotation"),
            };
            var at = Xyz(op["position"]);
            var text = Str(op, "text");
            TextNote note;
            if (op["width"] is JsonValue)
            {
                var w = Math.Clamp(Num(op, "width"), TextElement.GetMinimumAllowedWidth(_doc, type.Id), TextElement.GetMaximumAllowedWidth(_doc, type.Id));
                note = TextNote.Create(_doc, view.Id, at, w, text, options);
            }
            else
            {
                note = TextNote.Create(_doc, view.Id, at, text, options);
            }
            var formatted = note.GetFormattedText();
            formatted.SetBoldStatus(Bool(op, "bold"));
            formatted.SetItalicStatus(Bool(op, "italic"));
            formatted.SetUnderlineStatus(Bool(op, "underline"));
            formatted.SetAllCapsStatus(Bool(op, "all_caps"));
            note.SetFormattedText(formatted);
            foreach (var l in (op["leaders"] as JsonArray ?? new JsonArray()).OfType<JsonObject>())
            {
                var end = Xyz(l["end"]);
                var leader = note.AddLeader(end.X < at.X ? TextNoteLeaderTypes.TNLT_STRAIGHT_L : TextNoteLeaderTypes.TNLT_STRAIGHT_R);
                leader.End = end;
                if (l["elbow"] is JsonArray) leader.Elbow = Xyz(l["elbow"]);
            }
            Tags.SetText(note, Str(op, "content"), Str(op, "case"));
            Tag(note, op, true);
        }

        /// <summary>A duplicated linear `DimensionType` with font, size and
        /// style; the tick mark by arrowhead name.</summary>
        private void DimensionTypeOp(JsonObject op)
        {
            var name = Str(op, "name");
            var t = Existing(op) as DimensionType;
            var created = t == null;
            if (t == null)
            {
                var template = new FilteredElementCollector(_doc).OfClass(typeof(DimensionType)).Cast<DimensionType>()
                    .FirstOrDefault(x => x.StyleType == DimensionStyleType.Linear)
                    ?? throw new InvalidOperationException("no linear dimension type to copy");
                t = (DimensionType)template.Duplicate(UniqueName<DimensionType>(name, null));
            }
            else if (t.Name != name)
            {
                t.Name = UniqueName<DimensionType>(name, t);
            }
            TextParams(t, op);
            var tick = Arrowhead(Str(op, "tick_mark"));
            if (tick != ElementId.InvalidElementId) SetParam(t, BuiltInParameter.DIM_LEADER_ARROWHEAD, tick);
            Tag(t, op, created);
        }

        /// <summary>The Revit `Reference` of a Ferro anchor on a sent element.</summary>
        private Reference AnchorReference(JsonObject r)
        {
            var e = Need<Element>(Str(r, "element_uid"), "element");
            var anchor = Str(r, "anchor");
            Reference? found = (e, anchor) switch
            {
                (Wall w, "face_exterior") => HostObjectUtils.GetSideFaces(w, ShellLayerType.Exterior).FirstOrDefault(),
                (Wall w, "face_interior") => HostObjectUtils.GetSideFaces(w, ShellLayerType.Interior).FirstOrDefault(),
                (Grid g, "datum") => new Reference(g),
                (FamilyInstance fi, "center") => fi.GetReferences(FamilyInstanceReferenceType.CenterLeftRight).FirstOrDefault(),
                (FamilyInstance fi, "edge_left") => fi.GetReferences(FamilyInstanceReferenceType.Left).FirstOrDefault(),
                (FamilyInstance fi, "edge_right") => fi.GetReferences(FamilyInstanceReferenceType.Right).FirstOrDefault(),
                _ => null,
            };
            return found ?? throw new InvalidOperationException($"{anchor} of {e.Name} has no Revit reference");
        }

        /// <summary>`NewDimension` in the plan view of the level from the
        /// anchors' references; prefix, suffix and text override.</summary>
        private void DimensionOp(JsonObject op)
        {
            var view = PlanOf(op, "dimension");
            var refs = new ReferenceArray();
            foreach (var r in op["references"]!.AsArray().OfType<JsonObject>()) refs.Append(AnchorReference(r));
            var line = op["line"]!.AsArray();
            var z = view.GenLevel.Elevation;
            var a = Xyz(line[0]);
            var b = Xyz(line[1]);
            var bound = Line.CreateBound(new XYZ(a.X, a.Y, z), new XYZ(b.X, b.Y, z));
            Replace(op);
            var type = OptStr(op, "type_uid") is string tu && _byUid.TryGetValue(tu, out var te) && te is DimensionType dt ? dt : null;
            var dim = type == null
                ? _doc.Create.NewDimension(view, bound, refs)
                : _doc.Create.NewDimension(view, bound, refs, type);
            if (dim.NumberOfSegments == 0)
            {
                dim.Prefix = Str(op, "prefix");
                dim.Suffix = Str(op, "suffix");
                if (OptStr(op, "text_override") is string t) dim.ValueOverride = t;
            }
            else
            {
                foreach (DimensionSegment sg in dim.Segments)
                {
                    sg.Prefix = Str(op, "prefix");
                    sg.Suffix = Str(op, "suffix");
                    if (OptStr(op, "text_override") is string t) sg.ValueOverride = t;
                }
            }
            Tag(dim, op, true);
        }

        /// <summary>A tag of a sent element with the first loaded tag family
        /// of its category (rooms: `NewRoomTag`), free leader end and elbow.</summary>
        private void AnnotationTagOp(JsonObject op)
        {
            var view = PlanOf(op, "tag");
            var tagged = Need<Element>(Str(op, "tagged_uid"), "tagged element");
            var head = Xyz(op["head"]);
            Replace(op);
            Element tag;
            if (tagged is Autodesk.Revit.DB.Architecture.Room room)
            {
                tag = _doc.Create.NewRoomTag(new LinkElementId(room.Id), new UV(head.X, head.Y), view.Id);
            }
            else
            {
                var reference = new Reference(tagged);
                var leader = Bool(op, "leader");
                var it = IndependentTag.Create(_doc, view.Id, reference, leader, TagMode.TM_ADDBY_CATEGORY,
                    Bool(op, "vertical") ? TagOrientation.Vertical : TagOrientation.Horizontal, head);
                if (leader && op["end"] is JsonArray)
                {
                    it.LeaderEndCondition = LeaderEndCondition.Free;
                    it.SetLeaderEnd(reference, Xyz(op["end"]));
                    if (op["elbow"] is JsonArray)
                    {
                        it.SetLeaderElbow(reference, Xyz(op["elbow"]));
                    }
                }
                tag = it;
            }
            Tag(tag, op, true);
        }
    }
}
