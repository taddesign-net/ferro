// Executes the operations planned by the Rust core (ferro-revit::plan).
// No geometry decisions here: every length is already in feet and every
// placement already computed. Each operation is independent; one failure
// is reported and the rest continue.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json.Nodes;
using Autodesk.Revit.DB;
using Autodesk.Revit.DB.Structure;

namespace Ferro.Revit
{
    internal sealed class ApplyReport
    {
        public int Created, Updated, Deleted;
        public List<string> Problems { get; } = new();
        public override string ToString() =>
            $"{Created} created, {Updated} updated, {Deleted} deleted" +
            (Problems.Count == 0 ? "" : $"\n{Problems.Count} problem(s):\n- " + string.Join("\n- ", Problems.Take(12)));
    }

    internal sealed partial class Applier
    {
        private readonly Document _doc;
        private readonly Dictionary<string, Element> _byUid;
        private readonly ApplyReport _report = new();
        private Dictionary<string, int>? _worksetIds;
        private bool _worksetsWarned;

        public Applier(Document doc)
        {
            _doc = doc;
            _byUid = Tags.Index(doc);
        }

        /// <summary>Apply all operations inside one transaction.</summary>
        public ApplyReport Apply(JsonArray ops)
        {
            LoadDirectFamilies(ops);
            using var tx = new Transaction(_doc, "Ferro: pull changes");
            tx.Start();
            var options = tx.GetFailureHandlingOptions();
            options.SetFailuresPreprocessor(new QuietWarnings());
            tx.SetFailureHandlingOptions(options);
            foreach (var op in ops.OfType<JsonObject>())
            {
                var kind = Str(op, "op");
                try
                {
                    switch (kind)
                    {
                        case "delete": Delete(op); break;
                        case "material": Material(op); break;
                        case "parameter_definition": ParameterDefinitionOp(op); break;
                        case "level": Level(op); break;
                        case "wall_type": HostType(op, floor: false); break;
                        case "floor_type": HostType(op, floor: true); break;
                        case "wall": Wall(op); break;
                        case "floor": Floor(op); break;
                        case "opening": Opening(op); break;
                        case "direct_shape": DirectShape(op); break;
                        case "direct_family": TagDirectFamily(op); break;
                        case "family_instance": FamilyInstanceOp(op); break;
                        case "grid": GridOp(op); break;
                        case "reference_plane": ReferencePlaneOp(op); break;
                        case "sketch_plane": SketchPlaneOp(op); break;
                        case "site_location": SiteLocationOf(op); break;
                        case "phase": PhaseOp(op); break;
                        case "join_geometry": JoinGeometry(op); break;
                        case "room": RoomOp(op); break;
                        case "room_separation_line": RoomSeparationLineOp(op); break;
                        case "workset": WorksetOp(op); break;
                        case "workset_assignments": WorksetAssignmentsOp(op); break;
                        case "text_note_type": TextNoteTypeOp(op); break;
                        case "text_note": TextNoteOp(op); break;
                        case "dimension_type": DimensionTypeOp(op); break;
                        case "dimension": DimensionOp(op); break;
                        case "annotation_tag": AnnotationTagOp(op); break;
                        case "warning": _report.Problems.Add(Str(op, "message")); break;
                        default: _report.Problems.Add($"unknown operation {kind}"); break;
                    }
                }
                catch (Exception ex)
                {
                    _report.Problems.Add($"{kind} {Name(op)}: {ex.Message}");
                }
            }
            Tags.SaveKnownUids(_doc);
            if (_worksetIds != null) Tags.SaveWorksetIds(_doc, _worksetIds);
            tx.Commit();
            return _report;
        }

        // ------------------------------------------------------------ helpers

        private static string Str(JsonObject o, string k) => o[k]?.GetValue<string>() ?? "";
        private static string? OptStr(JsonObject o, string k) => o[k] is JsonValue v && v.TryGetValue<string>(out var s) ? s : null;
        private static double Num(JsonObject o, string k) => o[k]?.GetValue<double>() ?? 0.0;
        private static string Name(JsonObject o) => OptStr(o, "name") ?? Str(o, "uid");
        private static XYZ Xyz(JsonNode? p) => new(p![0]!.GetValue<double>(), p[1]!.GetValue<double>(), p[2]!.GetValue<double>());

        private Element? Existing(JsonObject op) =>
            _byUid.TryGetValue(Str(op, "uid"), out var e) && e.IsValidObject ? e : null;

        private T Need<T>(string uid, string what) where T : Element =>
            _byUid.TryGetValue(uid, out var e) && e.IsValidObject && e is T t
                ? t
                : throw new InvalidOperationException($"{what} {uid} is not in this model yet");

        private void Tag(Element e, JsonObject op, bool created)
        {
            Phases(e, op);
            Pin(e, op);
            Tags.Set(e, Str(op, "uid"), Str(op, "signature"));
            _byUid[Str(op, "uid")] = e;
            if (created) _report.Created++; else _report.Updated++;
        }

        private string UniqueName<T>(string name, Element? self) where T : Element
        {
            var taken = new FilteredElementCollector(_doc).OfClass(typeof(T))
                .Where(e => self == null || e.Id != self.Id).Select(e => e.Name).ToHashSet();
            if (!taken.Contains(name)) return name;
            for (var i = 2; ; i++)
                if (!taken.Contains($"{name} ({i})")) return $"{name} ({i})";
        }

        /// <summary>`Element.Pinned` from the op (ADR 0008); absent = not pinned.
        /// Elements are unpinned while an op edits them and pinned again in
        /// <see cref="Tag"/>.</summary>
        private static void Pin(Element e, JsonObject op)
        {
            var pinned = op["pinned"] is JsonValue v && v.TryGetValue<bool>(out var b) && b;
            if (e.Pinned != pinned) e.Pinned = pinned;
        }

        private static void Unpin(Element? e)
        {
            if (e != null && e.Pinned) e.Pinned = false;
        }

        private static void SetParam(Element e, BuiltInParameter p, double v) { var x = e.get_Parameter(p); if (x != null && !x.IsReadOnly) x.Set(v); }
        private static void SetParam(Element e, BuiltInParameter p, int v) { var x = e.get_Parameter(p); if (x != null && !x.IsReadOnly) x.Set(v); }
        private static void SetParam(Element e, BuiltInParameter p, ElementId v) { var x = e.get_Parameter(p); if (x != null && !x.IsReadOnly) x.Set(v); }

        // ------------------------------------------------------------ operations

        private void Delete(JsonObject op)
        {
            var e = _doc.GetElement(Str(op, "unique_id"));
            if (e == null) return;
            if (e is SketchPlane sp && !RetireSketchPlane(sp))
            {
                _byUid.Remove(Str(op, "ferro_uid"));
                return;
            }
            Unpin(e);
            _doc.Delete(e.Id);
            _byUid.Remove(Str(op, "ferro_uid"));
            _report.Deleted++;
        }

        /// <summary>Project location (M5-24.3): latitude / longitude in
        /// radians, time zone in hours, place name. Revit's SiteLocation
        /// elevation is read-only, so the op's `elevation` (feet) is not
        /// applied here.</summary>
        private void SiteLocationOf(JsonObject op)
        {
            var site = _doc.SiteLocation ?? throw new InvalidOperationException("this model has no site location");
            site.Latitude = Num(op, "latitude");
            site.Longitude = Num(op, "longitude");
            site.TimeZone = Num(op, "time_zone");
            var place = Str(op, "place");
            if (place.Length > 0) site.PlaceName = place;
            var created = Existing(op) == null;
            try { Tag(site, op, created); }
            catch (Exception ex)
            {
                // Values are applied; without the tag the op is just re-sent.
                _report.Problems.Add($"site location: not tagged ({ex.Message})");
            }
        }

        /// <summary>A static `ForgeTypeId` member by name, nested classes dotted:
        /// `GroupTypeId.Phasing`, `SpecTypeId.String.Text`. Null if absent.</summary>
        private static ForgeTypeId? TypeIdMember(Type owner, string dotted)
        {
            var parts = dotted.Split('.');
            Type? t = owner;
            foreach (var p in parts[..^1]) t = t?.GetNestedType(p);
            return t?.GetProperty(parts[^1], BindingFlags.Public | BindingFlags.Static)?.GetValue(null) as ForgeTypeId;
        }

        /// <summary>A project shared parameter: GUID, name, spec and
        /// `GroupTypeId` from the op, bound to its categories. A new one is
        /// made through a temporary shared parameter file. Revit cannot change
        /// a parameter's spec, so a mismatch is reported.</summary>
        private void ParameterDefinitionOp(JsonObject op)
        {
            var guid = Guid.Parse(Str(op, "guid"));
            var name = Str(op, "name");
            var group = TypeIdMember(typeof(GroupTypeId), Str(op, "group"))
                ?? throw new InvalidOperationException($"Revit has no GroupTypeId.{Str(op, "group")}");
            var spec = TypeIdMember(typeof(SpecTypeId), Str(op, "spec"))
                ?? throw new InvalidOperationException($"Revit has no SpecTypeId.{Str(op, "spec")}");
            var cats = new CategorySet();
            foreach (var c in op["categories"]!.AsArray())
            {
                var n = c!.GetValue<string>();
                var cat = Enum.TryParse<BuiltInCategory>(n, out var bic) ? Category.GetCategory(_doc, bic) : null;
                if (cat != null && cat.AllowsBoundParameters) cats.Insert(cat);
                else _report.Problems.Add($"parameter {name}: {n} takes no project parameters");
            }
            if (cats.IsEmpty) return;
            var create = _doc.Application.Create;
            Binding binding = Str(op, "binding") == "type" ? create.NewTypeBinding(cats) : create.NewInstanceBinding(cats);
            var existing = SharedParameterElement.Lookup(_doc, guid);
            if (existing != null)
            {
                var def = existing.GetDefinition();
                if (!def.GetDataType().Equals(spec))
                    _report.Problems.Add($"parameter {name}: Revit cannot change a parameter's type; delete it in Revit to send it again");
                if (!def.GetGroupTypeId().Equals(group)) def.SetGroupTypeId(group);
                if (!_doc.ParameterBindings.ReInsert(def, binding, group))
                    _doc.ParameterBindings.Insert(def, binding, group);
            }
            else
            {
                BindNewShared(guid, name, Str(op, "description"), spec, group, binding);
            }
            var element = SharedParameterElement.Lookup(_doc, guid)
                ?? throw new InvalidOperationException("the shared parameter was not created");
            Tag(element, op, created: existing == null);
        }

        private void BindNewShared(Guid guid, string name, string description, ForgeTypeId spec, ForgeTypeId group, Binding binding)
        {
            var app = _doc.Application;
            var previous = app.SharedParametersFilename;
            var path = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"ferro-shared-{guid:N}.txt");
            System.IO.File.WriteAllText(path, "");
            try
            {
                app.SharedParametersFilename = path;
                var file = app.OpenSharedParameterFile() ?? throw new InvalidOperationException("cannot open a shared parameter file");
                var options = new ExternalDefinitionCreationOptions(name, spec) { GUID = guid, Description = description };
                var def = file.Groups.Create("Ferro").Definitions.Create(options);
                if (!_doc.ParameterBindings.Insert(def, binding, group))
                    throw new InvalidOperationException($"a parameter named {name} already exists with another GUID");
            }
            finally
            {
                app.SharedParametersFilename = previous ?? "";
                try { System.IO.File.Delete(path); } catch (System.IO.IOException) { }
            }
        }

        private void Material(JsonObject op)
        {
            var name = Str(op, "name");
            var m = Existing(op) as Material
                ?? new FilteredElementCollector(_doc).OfClass(typeof(Material)).Cast<Material>().FirstOrDefault(x => x.Name == name);
            var created = m == null;
            m ??= (Material)_doc.GetElement(Autodesk.Revit.DB.Material.Create(_doc, UniqueName<Material>(name, null)));
            var c = op["color"]!;
            m.Color = new Color((byte)c[0]!.GetValue<int>(), (byte)c[1]!.GetValue<int>(), (byte)c[2]!.GetValue<int>());
            if (op["thermal"] is JsonObject th) ThermalAssetOf(m, th);
            if (op["physical"] is JsonObject ph) StructuralAssetOf(m, ph);
            Tag(m, op, created);
        }

        // Optional SI number from an asset object (null when absent).
        private static double? Si(JsonObject o, string k) =>
            o[k] is JsonValue v && v.TryGetValue<double>(out var d) ? d : null;

        private static double ToInternal(double v, ForgeTypeId unit) => UnitUtils.ConvertToInternalUnits(v, unit);

        /// <summary>Thermal asset from Ferro's `thermal` (SI units): reuse the
        /// material's own property set or create one.</summary>
        private void ThermalAssetOf(Material m, JsonObject t)
        {
            var asset = new ThermalAsset(UniqueName<PropertySetElement>(m.Name + " (Ferro thermal)", null), ThermalMaterialType.Solid);
            if (Si(t, "conductivity_w_mk") is double k) asset.ThermalConductivity = ToInternal(k, UnitTypeId.WattsPerMeterKelvin);
            if (Si(t, "specific_heat_j_kgk") is double cp) asset.SpecificHeat = ToInternal(cp, UnitTypeId.JoulesPerKilogramDegreeCelsius);
            if (Si(t, "density_kg_m3") is double rho) asset.Density = ToInternal(rho, UnitTypeId.KilogramsPerCubicMeter);
            if (Si(t, "emissivity") is double e) asset.Emissivity = e;
            if (_doc.GetElement(m.ThermalAssetId) is PropertySetElement pse)
            {
                asset.Name = pse.Name;
                pse.SetThermalAsset(asset);
            }
            else
            {
                m.SetMaterialAspectByPropertySet(MaterialAspect.Thermal, PropertySetElement.Create(_doc, asset).Id);
            }
        }

        /// <summary>Structural (physical) asset from Ferro's `physical` (SI units).</summary>
        private void StructuralAssetOf(Material m, JsonObject p)
        {
            var asset = new StructuralAsset(UniqueName<PropertySetElement>(m.Name + " (Ferro physical)", null), StructuralAssetClass.Generic);
            if (Si(p, "density_kg_m3") is double rho) asset.Density = ToInternal(rho, UnitTypeId.KilogramsPerCubicMeter);
            if (Si(p, "youngs_modulus_pa") is double e) asset.SetYoungModulus(ToInternal(e, UnitTypeId.Pascals));
            if (Si(p, "poisson_ratio") is double nu) asset.SetPoissonRatio(nu);
            if (Si(p, "thermal_expansion_per_k") is double a) asset.SetThermalExpansionCoefficient(ToInternal(a, UnitTypeId.InverseDegreesCelsius));
            if (_doc.GetElement(m.StructuralAssetId) is PropertySetElement pse)
            {
                asset.Name = pse.Name;
                pse.SetStructuralAsset(asset);
            }
            else
            {
                m.SetMaterialAspectByPropertySet(MaterialAspect.Structural, PropertySetElement.Create(_doc, asset).Id);
            }
        }

        private void Level(JsonObject op)
        {
            var name = Str(op, "name");
            var elev = Num(op, "elevation");
            var lvl = Existing(op) as Level
                ?? new FilteredElementCollector(_doc).OfClass(typeof(Level)).Cast<Level>().FirstOrDefault(x => x.Name == name);
            var created = lvl == null;
            Unpin(lvl);
            lvl ??= Autodesk.Revit.DB.Level.Create(_doc, elev);
            if (Math.Abs(lvl.Elevation - elev) > 1e-9) lvl.Elevation = elev;
            if (lvl.Name != name) lvl.Name = UniqueName<Level>(name, lvl);
            Tag(lvl, op, created);
        }

        // ------------------------------------------------------------ phases

        private Phase? PhaseNamed(string name)
        {
            foreach (Phase p in _doc.Phases)
                if (p.Name == name) return p;
            return null;
        }

        /// <summary>The Revit API cannot create phases: find the phase by name,
        /// else rename the phase at the same position, else report.</summary>
        /// <summary>Worksets are sent only to a workshared model; otherwise one
        /// warning (ADR 0020 §10).</summary>
        private bool WorksetsOff()
        {
            if (_doc.IsWorkshared) return false;
            if (!_worksetsWarned)
                _report.Problems.Add("ferro.revit.worksets_not_sent: this Revit model is not workshared, so Ferro worksets and element worksets are not sent");
            _worksetsWarned = true;
            return true;
        }

        /// <summary>A user workset: the one sent before (by uid), else one with
        /// the same name, else a new one; renamed and its visibility set.</summary>
        private void WorksetOp(JsonObject op)
        {
            if (WorksetsOff()) return;
            _worksetIds ??= Tags.WorksetIds(_doc);
            var uid = Str(op, "uid");
            var name = Str(op, "name");
            var user = new FilteredWorksetCollector(_doc).OfKind(WorksetKind.UserWorkset).ToList();
            var ws = _worksetIds.TryGetValue(uid, out var known) ? user.FirstOrDefault(w => w.Id.IntegerValue == known) : null;
            ws ??= user.FirstOrDefault(w => w.Name == name);
            if (ws == null)
            {
                ws = Workset.Create(_doc, name);
                _report.Created++;
            }
            else if (ws.Name != name)
            {
                if (WorksetTable.IsWorksetNameUnique(_doc, name))
                {
                    WorksetTable.RenameWorkset(_doc, ws.Id, name);
                    _report.Updated++;
                }
                else _report.Problems.Add($"workset {name}: another workset has this name; kept {ws.Name}");
            }
            var visible = op["visible_by_default"] is JsonValue v && v.TryGetValue<bool>(out var b) ? b : true;
            var defaults = WorksetDefaultVisibilitySettings.GetWorksetDefaultVisibilitySettings(_doc);
            if (defaults.IsWorksetVisible(ws.Id) != visible) defaults.SetWorksetVisibility(ws.Id, visible);
            _worksetIds[uid] = ws.Id.IntegerValue;
        }

        /// <summary>Each element's workset (`ELEM_PARTITION_PARAM`); elements
        /// that Revit will not move are counted in one problem.</summary>
        private void WorksetAssignmentsOp(JsonObject op)
        {
            if (WorksetsOff()) return;
            _worksetIds ??= Tags.WorksetIds(_doc);
            var kept = 0;
            foreach (var a in op["assignments"]?.AsArray().OfType<JsonObject>() ?? Enumerable.Empty<JsonObject>())
            {
                if (!_byUid.TryGetValue(Str(a, "element"), out var e) || !e.IsValidObject) continue;
                if (!_worksetIds.TryGetValue(Str(a, "workset"), out var ws)) { kept++; continue; }
                if (e.WorksetId.IntegerValue == ws) continue;
                var p = e.get_Parameter(BuiltInParameter.ELEM_PARTITION_PARAM);
                try
                {
                    if (p == null || p.IsReadOnly) { kept++; continue; }
                    p.Set(ws);
                    _report.Updated++;
                }
                catch (Exception) { kept++; }
            }
            if (kept > 0)
                _report.Problems.Add($"worksets: {kept} element(s) kept their Revit workset (read-only, owned by someone else, or the workset was not created)");
        }

        private void PhaseOp(JsonObject op)
        {
            var name = Str(op, "name");
            if (PhaseNamed(name) != null) return;
            var order = (int)Num(op, "order");
            if (order >= 0 && order < _doc.Phases.Size)
            {
                var p = _doc.Phases.get_Item(order);
                p.Name = name;
                _report.Updated++;
                return;
            }
            _report.Problems.Add($"phase {name}: add it in Manage > Phases (Revit cannot create phases from an add-in)");
        }

        /// <summary>PHASE_CREATED / PHASE_DEMOLISHED from phase names; only
        /// when the operation carries phases (unphased elements are left alone).</summary>
        private void Phases(Element e, JsonObject op)
        {
            var created = OptStr(op, "phase_created");
            var demolished = OptStr(op, "phase_demolished");
            if (created == null && demolished == null) return;
            if (created != null)
            {
                var p = PhaseNamed(created);
                if (p != null) SetParam(e, BuiltInParameter.PHASE_CREATED, p.Id);
                else _report.Problems.Add($"{Name(op)}: no phase {created}");
            }
            if (demolished == null) SetParam(e, BuiltInParameter.PHASE_DEMOLISHED, ElementId.InvalidElementId);
            else
            {
                var p = PhaseNamed(demolished);
                if (p != null) SetParam(e, BuiltInParameter.PHASE_DEMOLISHED, p.Id);
                else _report.Problems.Add($"{Name(op)}: no phase {demolished}");
            }
        }

        private CompoundStructure Structure(JsonObject op)
        {
            var layers = new List<CompoundStructureLayer>();
            foreach (var l in op["layers"]!.AsArray().OfType<JsonObject>())
            {
                var fn = Enum.TryParse<MaterialFunctionAssignment>(Str(l, "function"), out var f) ? f : MaterialFunctionAssignment.Structure;
                var mat = OptStr(l, "material_uid") is { } mu && _byUid.TryGetValue(mu, out var me) ? me.Id : ElementId.InvalidElementId;
                layers.Add(new CompoundStructureLayer(Num(l, "width"), fn, mat));
            }
            var cs = CompoundStructure.CreateSimpleCompoundStructure(layers);
            cs.SetNumberOfShellLayers(ShellLayerType.Exterior, (int)Num(op, "exterior_shells"));
            cs.SetNumberOfShellLayers(ShellLayerType.Interior, (int)Num(op, "interior_shells"));
            return cs;
        }

        private void HostType(JsonObject op, bool floor)
        {
            var name = Str(op, "name");
            HostObjAttributes? t = Existing(op) as HostObjAttributes;
            var created = t == null;
            if (t == null)
            {
                HostObjAttributes? template = floor
                    ? new FilteredElementCollector(_doc).OfClass(typeof(FloorType)).Cast<FloorType>().FirstOrDefault(x => !x.IsFoundationSlab)
                    : new FilteredElementCollector(_doc).OfClass(typeof(WallType)).Cast<WallType>().FirstOrDefault(x => x.Kind == WallKind.Basic);
                if (template == null) throw new InvalidOperationException(floor ? "no floor type to copy" : "no basic wall type to copy");
                t = (HostObjAttributes)(floor
                    ? ((FloorType)template).Duplicate(UniqueName<FloorType>(name, null))
                    : ((WallType)template).Duplicate(UniqueName<WallType>(name, null)));
            }
            else if (t.Name != name)
            {
                t.Name = floor ? UniqueName<FloorType>(name, t) : UniqueName<WallType>(name, t);
            }
            t.SetCompoundStructure(Structure(op));
            Tag(t, op, created);
        }

        private static Curve MakeCurve(JsonNode c)
        {
            var a = Xyz(c["start"]);
            var b = Xyz(c["end"]);
            return c["mid"] is JsonArray m ? Arc.Create(a, b, Xyz(m)) : Line.CreateBound(a, b);
        }

        private void Wall(JsonObject op)
        {
            var type = Need<WallType>(Str(op, "type_uid"), "wall type");
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var curve = MakeCurve(op["curve"]!);
            var w = Existing(op) as Wall;
            var created = w == null;
            Unpin(w);
            w ??= Autodesk.Revit.DB.Wall.Create(_doc, curve, type.Id, level.Id, Math.Max(Num(op, "height"), 1.0), Num(op, "base_offset"), false, false);
            if (w.WallType.Id != type.Id) w.ChangeTypeId(type.Id);
            SetParam(w, BuiltInParameter.WALL_BASE_CONSTRAINT, level.Id);
            SetParam(w, BuiltInParameter.WALL_BASE_OFFSET, Num(op, "base_offset"));
            // Location line first, then the curve, so the curve means that line.
            SetParam(w, BuiltInParameter.WALL_KEY_REF_PARAM, (int)Num(op, "location_line"));
            ((LocationCurve)w.Location).Curve = curve;
            if (OptStr(op, "top_level_uid") is { } top)
            {
                SetParam(w, BuiltInParameter.WALL_HEIGHT_TYPE, Need<Level>(top, "level").Id);
                SetParam(w, BuiltInParameter.WALL_TOP_OFFSET, Num(op, "top_offset"));
            }
            else
            {
                SetParam(w, BuiltInParameter.WALL_HEIGHT_TYPE, ElementId.InvalidElementId);
                SetParam(w, BuiltInParameter.WALL_USER_HEIGHT_PARAM, Num(op, "height"));
            }
            if (OptStr(op, "name") is { } n) w.get_Parameter(BuiltInParameter.ALL_MODEL_MARK)?.Set(n);
            JoinStates(w, op);
            Tag(w, op, created);
        }

        /// <summary>Wall end join states (M5-5.2): `disallow_join_start` /
        /// `disallow_join_end` absent = allowed.</summary>
        private static void JoinStates(Wall w, JsonObject op)
        {
            for (var end = 0; end < 2; end++)
            {
                var key = end == 0 ? "disallow_join_start" : "disallow_join_end";
                var disallow = op[key] is JsonValue v && v.TryGetValue<bool>(out var b) && b;
                var allowed = WallUtils.IsWallJoinAllowedAtEnd(w, end);
                if (disallow && allowed) WallUtils.DisallowWallJoinAtEnd(w, end);
                else if (!disallow && !allowed) WallUtils.AllowWallJoinAtEnd(w, end);
            }
        }

        /// <summary>A Ferro `join` row between two native elements: join their
        /// geometry and make `first` the cutting element. Idempotent (the op
        /// is re-sent on every sync, nothing is tagged).</summary>
        /// <summary>A room at its point (`NewRoom(level, UV)`); Revit finds
        /// the boundary. Upper limit: the upper level (else its own level)
        /// plus the limit offset.</summary>
        private void RoomOp(JsonObject op)
        {
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var p = Xyz(op["point"]);
            var room = Existing(op) as Autodesk.Revit.DB.Architecture.Room;
            var created = room == null;
            Unpin(room);
            if (room == null)
                room = _doc.Create.NewRoom(level, new UV(p.X, p.Y));
            else if (room.Location is LocationPoint lp)
                lp.Point = new XYZ(p.X, p.Y, lp.Point.Z);
            var upper = OptStr(op, "upper_level_uid") is { } up ? Need<Level>(up, "level").Id : level.Id;
            SetParam(room, BuiltInParameter.ROOM_UPPER_LEVEL, upper);
            SetParam(room, BuiltInParameter.ROOM_UPPER_OFFSET, Num(op, "limit_offset"));
            SetParam(room, BuiltInParameter.ROOM_LOWER_OFFSET, Num(op, "base_offset"));
            room.Name = Str(op, "name");
            room.Number = Str(op, "number");
            Tag(room, op, created);
        }

        /// <summary>A room separation line (`NewRoomBoundaryLines`) drawn in
        /// a plan view of its level; a changed line is drawn again.</summary>
        private void RoomSeparationLineOp(JsonObject op)
        {
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var curve = MakeCurve(op["curve"]!);
            var old = Existing(op);
            if (old != null)
            {
                Unpin(old);
                _doc.Delete(old.Id);
            }
            var view = new FilteredElementCollector(_doc).OfClass(typeof(ViewPlan)).Cast<ViewPlan>()
                .FirstOrDefault(v => !v.IsTemplate && v.GenLevel != null && v.GenLevel.Id == level.Id)
                ?? throw new InvalidOperationException($"no plan view of level {level.Name} to draw room separation lines in");
            var plane = SketchPlane.Create(_doc, Plane.CreateByNormalAndOrigin(XYZ.BasisZ, new XYZ(0, 0, level.Elevation)));
            var curves = new CurveArray();
            curves.Append(curve);
            var line = _doc.Create.NewRoomBoundaryLines(plane, curves, view).get_Item(0);
            Tag(line, op, old == null);
        }

        private void JoinGeometry(JsonObject op)
        {
            var first = Need<Element>(Str(op, "first_uid"), "element");
            var second = Need<Element>(Str(op, "second_uid"), "element");
            if (!JoinGeometryUtils.AreElementsJoined(_doc, first, second))
            {
                JoinGeometryUtils.JoinGeometry(_doc, first, second);
                _report.Created++;
            }
            if (!JoinGeometryUtils.IsCuttingElementInJoin(_doc, first, second))
            {
                JoinGeometryUtils.SwitchJoinOrder(_doc, first, second);
                _report.Updated++;
            }
        }

        private void Floor(JsonObject op)
        {
            var type = Need<FloorType>(Str(op, "type_uid"), "floor type");
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var loops = new List<CurveLoop>();
            foreach (var ring in op["loops"]!.AsArray().OfType<JsonArray>())
            {
                var pts = ring.Select(Xyz).ToList();
                var loop = new CurveLoop();
                for (var i = 0; i < pts.Count; i++) loop.Append(Line.CreateBound(pts[i], pts[(i + 1) % pts.Count]));
                loops.Add(loop);
            }
            // Floor sketches are replaced rather than edited (simple and reliable).
            var old = Existing(op);
            var created = old == null;
            Unpin(old);
            if (old != null) _doc.Delete(old.Id);
            var f = Autodesk.Revit.DB.Floor.Create(_doc, loops, type.Id, level.Id);
            SetParam(f, BuiltInParameter.FLOOR_HEIGHTABOVELEVEL_PARAM, Num(op, "offset"));
            Tag(f, op, created);
        }

        private FamilySymbol Symbol(string category, double width, double height)
        {
            var bic = category == "OST_Windows" ? BuiltInCategory.OST_Windows : BuiltInCategory.OST_Doors;
            var symbols = new FilteredElementCollector(_doc).OfClass(typeof(FamilySymbol)).OfCategory(bic).Cast<FamilySymbol>().ToList();
            if (symbols.Count == 0) throw new InvalidOperationException($"load a {(bic == BuiltInCategory.OST_Doors ? "door" : "window")} family first");
            var name = $"Ferro {Math.Round(width * 304.8)} x {Math.Round(height * 304.8)} mm";
            var sym = symbols.FirstOrDefault(s => s.Name == name);
            if (sym == null)
            {
                sym = (FamilySymbol)symbols[0].Duplicate(name);
                var (wp, hp) = bic == BuiltInCategory.OST_Doors
                    ? (BuiltInParameter.DOOR_WIDTH, BuiltInParameter.DOOR_HEIGHT)
                    : (BuiltInParameter.WINDOW_WIDTH, BuiltInParameter.WINDOW_HEIGHT);
                SetSize(sym, width, wp, BuiltInParameter.FAMILY_WIDTH_PARAM, "Width");
                SetSize(sym, height, hp, BuiltInParameter.FAMILY_HEIGHT_PARAM, "Height");
            }
            if (!sym.IsActive) sym.Activate();
            return sym;
        }

        private static void SetSize(Element e, double v, BuiltInParameter a, BuiltInParameter b, string name)
        {
            var p = e.get_Parameter(a) ?? e.get_Parameter(b) ?? e.LookupParameter(name);
            if (p != null && !p.IsReadOnly) p.Set(v);
        }

        private void Opening(JsonObject op)
        {
            var host = Need<Wall>(Str(op, "host_uid"), "wall");
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var sym = OptStr(op, "family_uid") is { } fam
                ? DirectSymbol(fam, Str(op, "type_name"))
                : Symbol(Str(op, "category"), Num(op, "width"), Num(op, "height"));
            var point = Xyz(op["point"]);
            var fi = Existing(op) as FamilyInstance;
            var created = fi == null;
            Unpin(fi);
            if (fi != null && fi.Host?.Id != host.Id)
            {
                _doc.Delete(fi.Id);
                fi = null;
            }
            fi ??= _doc.Create.NewFamilyInstance(point, sym, host, level, StructuralType.NonStructural);
            if (fi.Symbol.Id != sym.Id) fi.Symbol = sym;
            if (fi.Location is LocationPoint lp && !lp.Point.IsAlmostEqualTo(point)) lp.Point = point;
            SetParam(fi, BuiltInParameter.INSTANCE_SILL_HEIGHT_PARAM, Num(op, "sill"));
            if (OptStr(op, "name") is { } n) fi.get_Parameter(BuiltInParameter.ALL_MODEL_MARK)?.Set(n);
            Tag(fi, op, created);
        }

        // ------------------------------------------------------------ datums

        /// <summary>A grid (ADR 0015 §5). A grid's curve cannot be replaced in
        /// place, so a changed grid is recreated: one curve with
        /// <c>Grid.Create</c>, a chain with <c>MultiSegmentGrid.Create</c>.</summary>
        private void GridOp(JsonObject op)
        {
            var old = Existing(op);
            Unpin(old);
            if (old != null) _doc.Delete(old.Id);
            var curves = op["curves"]!.AsArray().Select(c => MakeCurve(c!)).ToList();
            Element g;
            if (curves.Count == 1)
                g = curves[0] is Arc a ? Grid.Create(_doc, a) : Grid.Create(_doc, (Line)curves[0]);
            else
            {
                var loop = new CurveLoop();
                foreach (var c in curves) loop.Append(c);
                var sketch = SketchPlane.Create(_doc, Plane.CreateByNormalAndOrigin(XYZ.BasisZ, XYZ.Zero));
                var typeId = _doc.GetDefaultElementTypeId(ElementTypeGroup.GridType);
                g = _doc.GetElement(MultiSegmentGrid.Create(_doc, typeId, loop, sketch.Id));
            }
            if (g is Grid grid && op["bottom"] is JsonValue && op["top"] is JsonValue)
                grid.SetVerticalExtents(Num(op, "bottom"), Num(op, "top"));
            var name = Str(op, "name");
            if (g.Name != name) g.Name = UniqueName<Grid>(name, g);
            Tag(g, op, old == null);
        }

        /// <summary>A reference plane (ADR 0015 §5), recreated when it changes:
        /// <c>NewReferencePlane(bubble, free, cut, view)</c>.</summary>
        private void ReferencePlaneOp(JsonObject op)
        {
            var old = Existing(op);
            Unpin(old);
            if (old != null) _doc.Delete(old.Id);
            var rp = _doc.Create.NewReferencePlane(
                Xyz(op["bubble_end"]), Xyz(op["free_end"]), Xyz(op["cut_vector"]), _doc.ActiveView);
            var name = OptStr(op, "name");
            if (!string.IsNullOrEmpty(name)) rp.Name = name;
            Tag(rp, op, old == null);
        }

        /// <summary>A work plane (ADR 0037 §6): a `SketchPlane` from the op's
        /// plane, then `View.SketchPlane` on each named view. Revit cannot move
        /// a sketch plane, so a changed plane makes a new one and retires the
        /// old.</summary>
        private void SketchPlaneOp(JsonObject op)
        {
            var plane = Plane.CreateByOriginAndBasis(Xyz(op["origin"]), Xyz(op["x_axis"]), Xyz(op["y_axis"]));
            var old = Existing(op) as SketchPlane;
            var sp = old != null && SamePlane(old.GetPlane(), plane) ? old : SketchPlane.Create(_doc, plane);
            if (old != null && sp.Id != old.Id) RetireSketchPlane(old);
            var name = Name(op);
            if (sp.Name != name)
            {
                try { sp.Name = UniqueName<SketchPlane>(name, sp); }
                catch (Autodesk.Revit.Exceptions.ArgumentException ex) { _report.Problems.Add($"work plane {name}: not renamed ({ex.Message})"); }
            }
            foreach (var v in op["views"]?.AsArray() ?? new JsonArray())
            {
                var vname = v!["name"]!.GetValue<string>();
                var vtype = Enum.TryParse<ViewType>(v["view_type"]!.GetValue<string>(), out var t) ? t : ViewType.Undefined;
                var view = new FilteredElementCollector(_doc).OfClass(typeof(View)).Cast<View>()
                    .FirstOrDefault(x => !x.IsTemplate && x.ViewType == vtype && x.Name == vname);
                if (view == null) { _report.Problems.Add($"work plane {name}: no {vtype} view named {vname}"); continue; }
                try { view.SketchPlane = sp; }
                catch (Autodesk.Revit.Exceptions.ArgumentException ex) { _report.Problems.Add($"work plane {name}: not set in {vname} ({ex.Message})"); }
            }
            Tag(sp, op, created: old == null);
        }

        private static bool SamePlane(Plane a, Plane b) =>
            a.Origin.IsAlmostEqualTo(b.Origin) && a.XVec.IsAlmostEqualTo(b.XVec) && a.YVec.IsAlmostEqualTo(b.YVec);

        /// <summary>Deletes a sketch plane nothing is drawn on; otherwise keeps
        /// it (deleting it would delete what Revit users drew on it) and says
        /// so. True when deleted.</summary>
        private bool RetireSketchPlane(SketchPlane sp)
        {
            if (sp.GetDependentElements(null).Any(id => id != sp.Id))
            {
                _report.Problems.Add($"work plane {sp.Name}: kept in Revit, elements are drawn on it");
                Tags.Clear(sp);
                return false;
            }
            Unpin(sp);
            _doc.Delete(sp.Id);
            return true;
        }

        private void DirectShape(JsonObject op)
        {
            var verts = op["vertices"]!.AsArray().Select(Xyz).ToList();
            var builder = new TessellatedShapeBuilder();
            builder.OpenConnectedFaceSet(false);
            foreach (var t in op["triangles"]!.AsArray())
            {
                var tri = new List<XYZ> { verts[t![0]!.GetValue<int>()], verts[t[1]!.GetValue<int>()], verts[t[2]!.GetValue<int>()] };
                builder.AddFace(new TessellatedFace(tri, ElementId.InvalidElementId));
            }
            builder.CloseConnectedFaceSet();
            builder.Target = TessellatedShapeBuilderTarget.AnyGeometry;
            builder.Fallback = TessellatedShapeBuilderFallback.Mesh;
            builder.Build();
            var geometry = builder.GetBuildResult().GetGeometricalObjects();
            var ds = Existing(op) as DirectShape;
            var created = ds == null;
            Unpin(ds);
            if (ds == null)
            {
                var bic = Enum.TryParse<BuiltInCategory>(Str(op, "category"), out var c) ? c : BuiltInCategory.OST_GenericModel;
                if (!Autodesk.Revit.DB.DirectShape.IsValidCategoryId(new ElementId(bic), _doc)) bic = BuiltInCategory.OST_GenericModel;
                ds = Autodesk.Revit.DB.DirectShape.CreateElement(_doc, new ElementId(bic));
                ds.ApplicationId = "Ferro";
                ds.ApplicationDataId = Str(op, "uid");
            }
            ds.SetShape(geometry);
            ds.SetName(Name(op));
            Tag(ds, op, created);
        }
    }

    /// <summary>Keep sync quiet: warnings (e.g. overlapping walls) do not stop it.</summary>
    internal sealed class QuietWarnings : IFailuresPreprocessor
    {
        public FailureProcessingResult PreprocessFailures(FailuresAccessor a)
        {
            foreach (var f in a.GetFailureMessages())
                if (f.GetSeverity() == FailureSeverity.Warning) a.DeleteWarning(f);
            return FailureProcessingResult.Continue;
        }
    }
}
