# 0034. Site: map, geolocation, site boundary and context from open data

- **Status:** Accepted (2026-12-02, director: yes to every owner question, see §Acceptance)
- **Date:** 2026-11-30
- **Affects:** D-103 (this ADR, builds on ADR 0015 §5 Toposolid, property line, site
  components and project base / survey point, and M5-24 `SiteLocation`); 05-naming
  (*Site map*, *Site boundary*, *Geolocation*, *Context*, *Context building*, *Geodata
  source*, *Attribution*); new crate `ferro-geo`; ADR 0032 (closed or open); TREE M8-3

## Context

Owner request #2 item 1 c–e: in the wizard (and later from the Manage tab) the user pans a
map to the site freely (skippable, no forced flow), draws the 2D site boundary with
Revit's property-line tools, and pulls terrain, surrounding buildings with heights,
imagery and trees into the model as context, for a "wow" on first use. Use better
sources than tad-sitemap where they exist. Owner answer B: **no API keys**; show the
attribution of every source.

tad-sitemap (the owner's code, free to port, answer A) uses only keyless sources:
OSM tiles and Esri World Imagery tiles, AWS Terrarium DEM (z15), OSM buildings via Overpass
(three mirrors) with OpenFreeMap vector tiles as fallback, Overture buildings PMTiles (STAC
release lookup) merged by centroid, heights from `height` / `building:levels` tags or level
defaults, Meta / WRI Global Canopy Height 1 m GeoTIFF plus OSM trees, Photon / Nominatim
geocoding. Its `SiteCompute` (DSM → ground filter, despike, water flattening, row-house
straightening) is plain data code.

Ferro already has (unstarted) `Toposolid` (M7-7.9.1), project base and survey point
(M7-7.9.2), site / planting categories (M7-7.9.3) and property lines (M7-7.9.5) in ADR 0015,
and `SiteLocation` (latitude, longitude, elevation, UTC offset) since M5-24.

## Decision

1. **Layers.** All fetching, tile decoding, GeoTIFF / PMTiles / vector-tile parsing and
   projection math to local metres live in a new crate **`ferro-geo`** (an edge crate,
   like `ferro-io`; no `ferro-core` dependency on it). It returns plain data (terrain grid,
   building rings with heights, tree points, image bytes with its bounds). `ferro-core`
   receives that data only through commands (`create_toposolid`, `create_context_buildings`,
   `place_family_instance`…), stays pure and never does IO. Caching on disk in
   `$FERRO_HOME/geo-cache` with each source's terms respected (max zoom, request rate,
   user agent "Ferro/<version>").
2. **Site map** (egui, reimplemented in Rust, not an embedded web view): slippy map with the
   OSM or imagery basemap, search box (Photon, Nominatim on Enter), pan / zoom freely, a
   pin for the project base point, a north arrow, and the attribution line of every visible
   source always shown at the bottom right. *Skip* is always there. Picking a place runs
   `set_site_location` (latitude, longitude, elevation from the DEM, UTC offset from the
   time zone of the point).
3. **Geolocation.** The internal origin is the project base point; model X east, Y north
   at the pin (local tangent plane, metres → mm at the edge); angle to true north 0 by
   default, editable (M7-7.9.2). Accuracy target: < 0.1 m within 2 km of the pin.
4. **Site boundary** = Revit's **property line** (ADR 0015 §5, category `property_lines`):
   drawn on the map or in a site plan with Revit's tools: *Create by sketching* (lines, arcs,
   pick lines / edges, closed loop required), *Create by entering distances and bearings*
   (table of rows distance | bearing N 45°30'00" E | arc radius, with "Add line", "Insert",
   "Up / Down", closure check showing the misclose). A real element with area and perimeter.
5. **Context** pulled within a radius chosen by the user (default 250 m, max 1 km):
   - **Terrain** → one `Toposolid` (type "Existing Terrain") from the DEM grid, cut to the
     radius, ground-filtered as `SiteCompute`.
   - **Buildings** → **context buildings**: extruded footprints as `Form` elements in
     category `Forms` (Revit `OST_Mass`, IFC `IfcBuildingElementProxy`), sitting on the
     terrain, with parameters `height`, `levels`, `source`, `source_id`, phase *Existing*,
     in a workset / filter "Context" so they can be hidden at once; excluded from
     quantities.
   - **Trees** → `planting` family instances (a built-in generic tree, height and crown
     from the canopy data).
   - **Imagery** → the terrain material's image texture (needs M5-4.5 `ImageMapping`
     rendering) and an optional site plan underlay.
   - **Roads, water, grass** → toposolid subdivisions (M7-7.9.4) when present.
   Everything is one undo group and can be refreshed or removed with one command.
6. **Sources** (keyless, attribution shown in the map, in Settings → *Map data* and in
   sheet / export metadata): the tad-sitemap set as the baseline, and a research leaf
   compares candidates and adopts any that is better and keyless with terms that allow use
   in a desktop app: imagery (Esri World Imagery, EOX Sentinel-2 cloudless, national
   open orthophotos), DEM (Copernicus GLO-30, AWS Terrarium, national LiDAR where open),
   buildings (OSM, Overture, Google Open Buildings 2.5D for heights, Microsoft footprints),
   trees (Meta / WRI canopy height). Each adopted source is pinned in a source table
   (`ferro-geo::sources`) with URL, licence, attribution text, max zoom and rate limit; a
   source whose terms forbid this use is not adopted, whatever its quality.
7. **Closed or open, free or paid** (ADR 0032, accepted): `ferro-geo` is closed; the
   attribution and source table are public in the docs. The site map and context are **free**
   (they run on the user's machine against keyless public sources).

## Alternatives considered

- Embed the existing Leaflet page in a web view (wry). Rejected: a second UI stack, a
  browser engine dependency on Linux, and the owner wants Ferro's look; the fetch logic is
  small and ports well.
- Context buildings as a new category. Rejected: Revit and IFC have none; `OST_Mass` is
  what Revit users use for context.

## Consequences

- New crate `ferro-geo` (owner team: interop) with a dependency ADR when it adds crates
  (GeoTIFF, PMTiles, MVT decoding); its HTTP goes through the existing services HTTP layer.
- Glossary entries; spec 03 for context buildings; drawing-tools property-line tools;
  app-ui map page; viewport-render image textures; qa-release offline fixtures (recorded
  tiles) so tests never hit the network.

## Acceptance (2026-12-02)

The director accepted this ADR in full and said yes to each owner question:

- Keyless sources only: tad-sitemap's set as the baseline, plus better keyless sources found by the research leaf (M8-3.2), adopted only when their terms allow use in a desktop app.
- Context buildings are `Form` elements in category `Forms` (Revit `OST_Mass`); no new category.
- `ferro-geo` is closed; the site map and context are free.
- Context radius: 250 m by default, 1 km at most.

tad-sitemap lives inside the tad-tools repository, so the gate in ADR 0035 §Acceptance (the owner
rotates the tad-tools secrets first) applies to every leaf that ports its code.
