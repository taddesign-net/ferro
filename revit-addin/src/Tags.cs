// Ferro uid + signature stored on Revit elements (Extensible Storage), and
// the list of uids known after the last sync (on Project Information).

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Autodesk.Revit.DB;
using Autodesk.Revit.DB.ExtensibleStorage;

namespace Ferro.Revit
{
    internal static class Tags
    {
        private static readonly Guid ElementSchemaId = new("8b3c2f4e-6a1d-4d7e-9f20-5c4b1a7e3d11");
        private static readonly Guid ProjectSchemaId = new("8b3c2f4e-6a1d-4d7e-9f20-5c4b1a7e3d12");
        private static readonly Guid WorksetSchemaId = new("8b3c2f4e-6a1d-4d7e-9f20-5c4b1a7e3d13");
        private static readonly Guid TextSchemaId = new("8b3c2f4e-6a1d-4d7e-9f20-5c4b1a7e3d14");

        private static Schema TextSchema()
        {
            var s = Schema.Lookup(TextSchemaId);
            if (s != null) return s;
            var b = new SchemaBuilder(TextSchemaId);
            b.SetSchemaName("FerroText");
            b.SetReadAccessLevel(AccessLevel.Public);
            b.SetWriteAccessLevel(AccessLevel.Public);
            b.SetVendorId("FERRO");
            b.AddSimpleField("Content", typeof(string));
            b.AddSimpleField("Case", typeof(string));
            return b.Finish();
        }

        /// <summary>The Ferro text and case of a text note (Revit shows a
        /// transformed string for lower / title case; ADR 0016 §7).</summary>
        public static void SetText(Element e, string content, string textCase)
        {
            var ent = new Entity(TextSchema());
            ent.Set("Content", content);
            ent.Set("Case", textCase);
            e.SetEntity(ent);
        }

        /// <summary>The stored Ferro text and case of a text note, or null.</summary>
        public static (string Content, string Case)? Text(Element e)
        {
            var s = Schema.Lookup(TextSchemaId);
            if (s == null) return null;
            var ent = e.GetEntity(s);
            return ent.IsValid() ? (ent.Get<string>("Content") ?? "", ent.Get<string>("Case") ?? "as_typed") : null;
        }

        private static Schema ElementSchema()
        {
            var s = Schema.Lookup(ElementSchemaId);
            if (s != null) return s;
            var b = new SchemaBuilder(ElementSchemaId);
            b.SetSchemaName("FerroElement");
            b.SetReadAccessLevel(AccessLevel.Public);
            b.SetWriteAccessLevel(AccessLevel.Public);
            b.SetVendorId("FERRO");
            b.AddSimpleField("Uid", typeof(string));
            b.AddSimpleField("Signature", typeof(string));
            return b.Finish();
        }

        private static Schema ProjectSchema()
        {
            var s = Schema.Lookup(ProjectSchemaId);
            if (s != null) return s;
            var b = new SchemaBuilder(ProjectSchemaId);
            b.SetSchemaName("FerroProject");
            b.SetReadAccessLevel(AccessLevel.Public);
            b.SetWriteAccessLevel(AccessLevel.Public);
            b.SetVendorId("FERRO");
            b.AddSimpleField("KnownUids", typeof(string));
            return b.Finish();
        }

        // Revit worksets are not elements and cannot carry a tag, so the
        // Ferro uid -> WorksetId map lives on Project Information.
        private static Schema WorksetSchema()
        {
            var s = Schema.Lookup(WorksetSchemaId);
            if (s != null) return s;
            var b = new SchemaBuilder(WorksetSchemaId);
            b.SetSchemaName("FerroWorksets");
            b.SetReadAccessLevel(AccessLevel.Public);
            b.SetWriteAccessLevel(AccessLevel.Public);
            b.SetVendorId("FERRO");
            b.AddSimpleField("WorksetIds", typeof(string));
            return b.Finish();
        }

        /// <summary>Revit workset id of each Ferro workset uid sent before.</summary>
        public static Dictionary<string, int> WorksetIds(Document doc)
        {
            var s = Schema.Lookup(WorksetSchemaId);
            if (s == null) return new Dictionary<string, int>();
            var ent = doc.ProjectInformation.GetEntity(s);
            if (!ent.IsValid()) return new Dictionary<string, int>();
            try { return JsonSerializer.Deserialize<Dictionary<string, int>>(ent.Get<string>("WorksetIds") ?? "{}") ?? new Dictionary<string, int>(); }
            catch (JsonException) { return new Dictionary<string, int>(); }
        }

        /// <summary>Remember the workset ids (inside a transaction).</summary>
        public static void SaveWorksetIds(Document doc, Dictionary<string, int> ids)
        {
            var ent = new Entity(WorksetSchema());
            ent.Set("WorksetIds", JsonSerializer.Serialize(new SortedDictionary<string, int>(ids)));
            doc.ProjectInformation.SetEntity(ent);
        }

        /// <summary>Ferro uid of an element, or null.</summary>
        public static string? Uid(Element e)
        {
            var s = Schema.Lookup(ElementSchemaId);
            if (s == null) return null;
            var ent = e.GetEntity(s);
            if (!ent.IsValid()) return null;
            var v = ent.Get<string>("Uid");
            return string.IsNullOrEmpty(v) ? null : v;
        }

        public static string Signature(Element e)
        {
            var s = Schema.Lookup(ElementSchemaId);
            if (s == null) return "";
            var ent = e.GetEntity(s);
            return ent.IsValid() ? ent.Get<string>("Signature") ?? "" : "";
        }

        /// <summary>Tag an element (inside a transaction).</summary>
        public static void Set(Element e, string uid, string signature)
        {
            var s = ElementSchema();
            var ent = new Entity(s);
            ent.Set("Uid", uid);
            ent.Set("Signature", signature);
            e.SetEntity(ent);
        }

        /// <summary>Remove an element's tag (inside a transaction).</summary>
        public static void Clear(Element e)
        {
            var s = Schema.Lookup(ElementSchemaId);
            if (s != null) e.DeleteEntity(s);
        }

        /// <summary>All tagged elements, by Ferro uid.</summary>
        public static Dictionary<string, Element> Index(Document doc)
        {
            var map = new Dictionary<string, Element>();
            var s = Schema.Lookup(ElementSchemaId);
            if (s == null) return map;
            var all = new FilteredElementCollector(doc).WherePasses(new ExtensibleStorageFilter(ElementSchemaId));
            foreach (var e in all)
            {
                var uid = Uid(e);
                if (uid != null) map[uid] = e;
            }
            // Types are not returned by instance collectors on some versions.
            var types = new FilteredElementCollector(doc).WhereElementIsElementType().WherePasses(new ExtensibleStorageFilter(ElementSchemaId));
            foreach (var e in types)
            {
                var uid = Uid(e);
                if (uid != null) map[uid] = e;
            }
            return map;
        }

        public static List<string> KnownUids(Document doc)
        {
            var s = Schema.Lookup(ProjectSchemaId);
            if (s == null) return new List<string>();
            var ent = doc.ProjectInformation.GetEntity(s);
            if (!ent.IsValid()) return new List<string>();
            try { return JsonSerializer.Deserialize<List<string>>(ent.Get<string>("KnownUids") ?? "[]") ?? new List<string>(); }
            catch (JsonException) { return new List<string>(); }
        }

        /// <summary>Remember the uids present now (inside a transaction).</summary>
        public static void SaveKnownUids(Document doc)
        {
            var uids = Index(doc).Keys.OrderBy(u => u).ToList();
            var ent = new Entity(ProjectSchema());
            ent.Set("KnownUids", JsonSerializer.Serialize(uids));
            doc.ProjectInformation.SetEntity(ent);
        }
    }
}
