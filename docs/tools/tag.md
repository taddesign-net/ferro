# Tag

Purpose: place an `AnnotationTag` on one element (Revit *Tag by
Category*). Team: drawing-tools. Shortcut: TG. Status: partial.
Code: `ferro-app/src/tools/annotation_tag.rs` (`ANNOTATION_TAG` methods),
engine in `tools/method.rs`; Ribbon *Annotate* › Tag. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
1. `annotation_tag.click`: click an element; its tag goes where you
   click, no leader.
2. `annotation_tag.leader` (Revit's *Leader* box): click an element (the
   leader points there), then where the tag goes.

## Click sequence
Fixed-count methods commit at their last pick. The command ends after
one use (Revit repeats with *Multiple*).

## Typed values (VCB)
None.

## Snaps / inference
Shared snap: the element under the cursor is the one tagged. Scope and
facing as the Text tool: view tag in a saved view (camera-facing in 3D,
in the view plane in plan / section), model tag in the default 3D view.

## Commands emitted
`create_annotation_tag` with `tagged`, `head`, `scope`, `facing`;
method 2 adds `leader: true` and `end`. The tag type is the category's
default (doors and windows show their Mark).

## Failures surfaced
Preview refusals: "Click an element to tag." (method 2 at the head
click), "The tag is on the leader's end."; core failures in the status
line (`ferro.annotation.not_taggable` for types, levels, views,
annotation).

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.
- The Create palette entry that tagged the first taggable element is
  gone: the tool replaces it.

## Lessons
- A two-pick method refuses only at its last pick: a click off any
  element as the leader end is refused at the head click.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `tag_on_a_door`; ui-run
`qa/ui/tag_door.json` (a door with Mark D01: a tag, then one with a
leader).

## Gaps vs free-3D principle
*Tag All* stays the `tag_all` entry (`create_annotation_tags`); no
*Multiple*, no orientation (horizontal / vertical) option, the leader
end is a free point (not attached to the element), tag type picked on
the fly not yet.
