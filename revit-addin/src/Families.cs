// Direct families (ADR 0030 §1): a Ferro family whose geometry became Direct
// is built as a Revit loadable family from a template, its solids added as
// FreeFormElements, one family type per Ferro type, then loaded. Family
// documents cannot be loaded while the project has an open transaction, so
// they are built before the main transaction and tagged inside it.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using Autodesk.Revit.DB;
using Autodesk.Revit.DB.Structure;

namespace Ferro.Revit
{
    internal sealed partial class Applier
    {
        private readonly Dictionary<string, (Family Family, JsonObject Op)> _loaded = new();

        /// <summary>Build and load every <c>direct_family</c> op (no transaction open).</summary>
        private void LoadDirectFamilies(JsonArray ops)
        {
            foreach (var op in ops.OfType<JsonObject>().Where(o => Str(o, "op") == "direct_family"))
            {
                try { _loaded[Str(op, "uid")] = (BuildFamily(op), op); }
                catch (Exception ex) { _report.Problems.Add($"direct_family {Name(op)}: {ex.Message}"); }
            }
        }

        /// <summary>Name and tag the families loaded before the transaction.</summary>
        private void TagDirectFamily(JsonObject op)
        {
            if (!_loaded.TryGetValue(Str(op, "uid"), out var l)) return;
            var created = Existing(op) == null;
            var name = Name(op);
            if (l.Family.Name != name) l.Family.Name = UniqueName<Family>(name, l.Family);
            Tags.Set(l.Family, Str(op, "uid"), Str(op, "signature"));
            _byUid[Str(op, "uid")] = l.Family;
            if (created) _report.Created++; else _report.Updated++;
        }

        private Family BuildFamily(JsonObject op)
        {
            var existing = Existing(op) as Family;
            var app = _doc.Application;
            var fam = existing != null ? _doc.EditFamily(existing) : app.NewFamilyDocument(TemplatePath(app, Str(op, "template")));
            try
            {
                using (var t = new Transaction(fam, "Ferro: direct family"))
                {
                    t.Start();
                    if (Enum.TryParse<BuiltInCategory>(Str(op, "category"), out var bic) && Category.GetCategory(fam, bic) is { } cat)
                    {
                        try { fam.OwnerFamily.FamilyCategory = cat; }
                        catch (Autodesk.Revit.Exceptions.ArgumentException) { }
                    }
                    var old = new FilteredElementCollector(fam).OfClass(typeof(FreeFormElement)).ToElementIds().ToList();
                    if (old.Count > 0) fam.Delete(old);
                    foreach (var solid in Solids(op["solid"]!.AsObject()))
                        FreeFormElement.Create(fam, solid);
                    FamilyTypes(fam.FamilyManager, op);
                    t.Commit();
                }
                return fam.LoadFamily(_doc, new OverwriteFamily());
            }
            finally
            {
                fam.Close(false);
            }
        }

        private static string TemplatePath(Autodesk.Revit.ApplicationServices.Application app, string template)
        {
            var names = template switch
            {
                "door" => new[] { "Metric Door.rft", "Door.rft" },
                "window" => new[] { "Metric Window.rft", "Window.rft" },
                _ => new[] { "Metric Generic Model.rft", "Generic Model.rft" },
            };
            var root = app.FamilyTemplatePath;
            foreach (var n in names)
            {
                var hit = Directory.Exists(root)
                    ? Directory.EnumerateFiles(root, n, SearchOption.AllDirectories).FirstOrDefault()
                    : null;
                if (hit != null) return hit;
            }
            throw new InvalidOperationException($"no family template {names[0]} under {root}");
        }

        /// <summary>The op's mesh as solids (TessellatedShapeBuilder, solid target).</summary>
        private static IEnumerable<Solid> Solids(JsonObject mesh)
        {
            var verts = mesh["vertices"]!.AsArray().Select(Xyz).ToList();
            var builder = new TessellatedShapeBuilder();
            builder.OpenConnectedFaceSet(true);
            foreach (var t in mesh["triangles"]!.AsArray())
            {
                var tri = new List<XYZ> { verts[t![0]!.GetValue<int>()], verts[t[1]!.GetValue<int>()], verts[t[2]!.GetValue<int>()] };
                builder.AddFace(new TessellatedFace(tri, ElementId.InvalidElementId));
            }
            builder.CloseConnectedFaceSet();
            builder.Target = TessellatedShapeBuilderTarget.Solid;
            builder.Fallback = TessellatedShapeBuilderFallback.Abort;
            builder.Build();
            var solids = builder.GetBuildResult().GetGeometricalObjects().OfType<Solid>().Where(s => s.Volume > 0).ToList();
            if (solids.Count == 0) throw new InvalidOperationException("the family geometry is not a closed solid");
            return solids;
        }

        /// <summary>One family type per Ferro type name; doors and windows get
        /// the template opening's width and height in each.</summary>
        private static void FamilyTypes(FamilyManager fm, JsonObject op)
        {
            var size = op["opening"] as JsonArray;
            foreach (var name in op["types"]!.AsArray().Select(n => n!.GetValue<string>()))
            {
                var ft = fm.Types.Cast<FamilyType>().FirstOrDefault(x => x.Name == name) ?? fm.NewType(name);
                fm.CurrentType = ft;
                if (size == null) continue;
                SetFamilyLength(fm, size[0]!.GetValue<double>(), BuiltInParameter.DOOR_WIDTH, BuiltInParameter.WINDOW_WIDTH, BuiltInParameter.FAMILY_WIDTH_PARAM, "Width");
                SetFamilyLength(fm, size[1]!.GetValue<double>(), BuiltInParameter.DOOR_HEIGHT, BuiltInParameter.WINDOW_HEIGHT, BuiltInParameter.FAMILY_HEIGHT_PARAM, "Height");
            }
        }

        private static void SetFamilyLength(FamilyManager fm, double v, BuiltInParameter a, BuiltInParameter b, BuiltInParameter c, string name)
        {
            var p = fm.get_Parameter(a) ?? fm.get_Parameter(b) ?? fm.get_Parameter(c) ?? fm.get_Parameter(name);
            if (p != null && !p.IsReadOnly && p.Formula == null) fm.Set(p, v);
        }

        /// <summary>The loaded symbol of a Direct family by type name.</summary>
        private FamilySymbol DirectSymbol(string familyUid, string typeName)
        {
            var family = _loaded.TryGetValue(familyUid, out var l)
                ? l.Family
                : Need<Family>(familyUid, "family");
            var sym = family.GetFamilySymbolIds().Select(id => _doc.GetElement(id)).OfType<FamilySymbol>()
                .FirstOrDefault(s => s.Name == typeName)
                ?? throw new InvalidOperationException($"{family.Name} has no type {typeName}");
            if (!sym.IsActive) sym.Activate();
            return sym;
        }

        /// <summary>An instance of a Direct family that no wall hosts.</summary>
        private void FamilyInstanceOp(JsonObject op)
        {
            var sym = DirectSymbol(Str(op, "family_uid"), Str(op, "type_name"));
            var level = Need<Level>(Str(op, "level_uid"), "level");
            var point = Xyz(op["point"]);
            var fi = Existing(op) as FamilyInstance;
            var created = fi == null;
            Unpin(fi);
            if (fi != null && fi.Symbol.Family.Id != sym.Family.Id)
            {
                _doc.Delete(fi.Id);
                fi = null;
            }
            fi ??= _doc.Create.NewFamilyInstance(point, sym, level, StructuralType.NonStructural);
            if (fi.Symbol.Id != sym.Id) fi.Symbol = sym;
            if (fi.Location is LocationPoint lp)
            {
                if (!lp.Point.IsAlmostEqualTo(point)) lp.Point = point;
                var turn = Num(op, "rotation") - lp.Rotation;
                if (Math.Abs(turn) > 1e-9) lp.Rotate(Line.CreateUnbound(point, XYZ.BasisZ), turn);
            }
            SetParam(fi, BuiltInParameter.INSTANCE_FREE_HOST_OFFSET_PARAM, Num(op, "offset"));
            Flip(fi, Bool(op, "flip_hand"), Bool(op, "flip_facing"));
            Tag(fi, op, created);
        }

        /// <summary>Bring HandFlipped / FacingFlipped to the op's flips (after placement and rotation).</summary>
        private void Flip(FamilyInstance fi, bool hand, bool facing)
        {
            if (fi.HandFlipped != hand)
            {
                if (fi.CanFlipHand) fi.flipHand();
                else _report.Problems.Add($"family_instance {fi.Name}: Revit cannot flip its hand");
            }
            if (fi.FacingFlipped != facing)
            {
                if (fi.CanFlipFacing) fi.flipFacing();
                else _report.Problems.Add($"family_instance {fi.Name}: Revit cannot flip its facing");
            }
        }
    }

    /// <summary>Reloading a Direct family replaces the project's copy and its parameter values.</summary>
    internal sealed class OverwriteFamily : IFamilyLoadOptions
    {
        public bool OnFamilyFound(bool familyInUse, out bool overwriteParameterValues)
        {
            overwriteParameterValues = true;
            return true;
        }

        public bool OnSharedFamilyFound(Family sharedFamily, bool familyInUse, out FamilySource source, out bool overwriteParameterValues)
        {
            source = FamilySource.Family;
            overwriteParameterValues = true;
            return true;
        }
    }
}
