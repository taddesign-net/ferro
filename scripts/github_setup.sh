#!/usr/bin/env bash
# Set up the Ferro repository on GitHub: labels, org teams (one per Ferro team,
# plus maintainers) with write access for CODEOWNERS, and branch protection of main.
#
#   scripts/github_setup.sh                 # dry run: prints the gh api calls
#   scripts/github_setup.sh --apply         # runs them (needs gh auth as an org owner)
#   scripts/github_setup.sh --repo taddesign-net/ferro --apply
#
# Safe to run again: existing labels are updated, existing teams are kept.
set -euo pipefail

repo="taddesign-net/ferro"
apply=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --apply) apply=1; shift ;;
    --repo) repo="$2"; shift 2 ;;
    *) echo "usage: scripts/github_setup.sh [--repo ORG/NAME] [--apply]" >&2; exit 2 ;;
  esac
done
org="${repo%%/*}"

# Prints a gh call; runs it with --apply. Extra stdin (JSON) is passed through.
run() {
  local a line="gh"
  for a in "$@"; do
    if [[ "$a" =~ ^[A-Za-z0-9_./=:@-]+$ ]]; then line+=" $a"; else line+=" '${a//\'/\'\\\'\'}'"; fi
  done
  echo "$line"
  if [[ "$apply" == 1 ]]; then gh "$@" >/dev/null; fi
}

echo "# repository: $repo ($( [[ $apply == 1 ]] && echo apply || echo dry run ))"

echo "# labels"
labels=(
  "student|0e8a16|Việc dành cho học viên BIM / for BIM students"
  "good first issue|7057ff|Good for newcomers"
  "bim|1d76db|BIM elements, parameters, Revit workflows"
  "family|fbca04|Loadable families and the library"
  "docs|0075ca|Documentation"
  "ui-test|c5def5|qa/ui scripts and on-screen checks"
  "revit-parity|d93f0b|Gap with Revit"
  "needs-verify|e99695|Done, waiting for a non-author to verify"
  "bug|d73a4a|Something is wrong"
)
for l in "${labels[@]}"; do
  IFS='|' read -r name color desc <<<"$l"
  if [[ "$apply" == 1 ]] && gh api "repos/$repo/labels/${name// /%20}" >/dev/null 2>&1; then
    run api -X PATCH "repos/$repo/labels/${name// /%20}" -f "color=$color" -f "description=$desc"
  else
    run api -X POST "repos/$repo/labels" -f "name=$name" -f "color=$color" -f "description=$desc"
  fi
done

echo "# org teams (write access: CODEOWNERS only counts teams that can write)"
teams=(maintainers brain coordinator core-geometry kernel bim-model families drawing-tools
  viewport-render app-ui interop ai-agents qa-release it)
for t in "${teams[@]}"; do
  if [[ "$apply" == 1 ]] && gh api "orgs/$org/teams/$t" >/dev/null 2>&1; then
    echo "# team $t exists"
  else
    run api -X POST "orgs/$org/teams" -f "name=$t" -f "privacy=closed" \
      -f "description=Ferro $t team (docs/teams/)"
  fi
  perm=push
  [[ "$t" == maintainers ]] && perm=maintain
  run api -X PUT "orgs/$org/teams/$t/repos/$repo" -f "permission=$perm"
done

echo "# branch protection of main"
protection='{
  "required_status_checks": {"strict": true, "contexts": ["ci", "cla"]},
  "enforce_admins": false,
  "required_pull_request_reviews": {
    "required_approving_review_count": 1,
    "require_code_owner_reviews": true,
    "dismiss_stale_reviews": true
  },
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false,
  "required_conversation_resolution": true
}'
echo "$protection"
if [[ "$apply" == 1 ]]; then
  echo "$protection" | run api -X PUT "repos/$repo/branches/main/protection" --input -
else
  run api -X PUT "repos/$repo/branches/main/protection" --input -
fi
echo "# done"
