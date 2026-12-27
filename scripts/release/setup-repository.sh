#!/bin/bash
# Sets up on GitHub what the release workflows need. Can be run again at any time.
#
#   scripts/release/setup-repository.sh KEY_FILE PRERELEASE_KEY_FILE
#
# KEY_FILE is the private key that belongs to src/update/public-key.txt, and PRERELEASE_KEY_FILE the
# one that belongs to src/update/prerelease-public-key.txt. Needs gh, signed in as
# someone who administers the repository. Run it once the workflows are on main.
set -euo pipefail
cd "$(dirname "$0")/../.."
key=${1:?the file with the private key for updates}
prerelease_key=${2:?the file with the private key for pre-releases}
repository=$(gh repo view --json nameWithOwner --jq .nameWithOwner)

node --input-type=module - "$key" "$prerelease_key" << 'JS'
import { readFileSync } from "node:fs";
import { publicKey } from "./scripts/release/lib.mjs";
const names = ["src/update/public-key.txt", "src/update/prerelease-public-key.txt"];
names.forEach((name, index) => {
  const key = publicKey(readFileSync(process.argv[2 + index], "utf8"));
  if (key === readFileSync(name, "utf8").trim()) return;
  console.error(`The key in ${process.argv[2 + index]} does not belong to ${name}.`);
  process.exit(1);
});
JS

echo "Setting up $repository"

gh label create release/patch --color 0E8A16 --force --description "Release this pull request as a patch version"
gh label create release/minor --color 1D76DB --force --description "Release this pull request as a minor version"
gh label create release/major --color B60205 --force --description "Release this pull request as a major version"

if ! gh api "repos/$repository/branches/develop" --silent 2> /dev/null; then
    main=$(gh api "repos/$repository/git/ref/heads/main" --jq .object.sha)
    gh api "repos/$repository/git/refs" --silent -f ref=refs/heads/develop -f sha="$main"
fi
gh repo edit "$repository" --default-branch develop --enable-merge-commit

# The workflows open the release pull request themselves.
gh api -X PUT "repos/$repository/actions/permissions/workflow" \
    -f default_workflow_permissions=read -F can_approve_pull_request_reviews=true

# Publishing waits for the person who runs this, and only runs from these branches.
user=$(gh api user --jq .id)
gh api -X PUT "repos/$repository/environments/production" --silent --input - << JSON
{
  "reviewers": [{ "type": "User", "id": $user }],
  "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true }
}
JSON
# Candidates are signed as they are built, so that one waits for nobody. Its key only counts for those
# who asked for pre-releases.
gh api -X PUT "repos/$repository/environments/prerelease" --silent --input - << JSON
{ "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
JSON
for environment in production prerelease; do
    policies=repos/$repository/environments/$environment/deployment-branch-policies
    existing=$(gh api "$policies" --jq '.branch_policies[].name')
    for branch in develop main; do
        grep -qx "$branch" <<< "$existing" || gh api "$policies" --silent -f name="$branch" -f type=branch
    done
done
gh secret set UPDATE_SIGNING_KEY --repo "$repository" --env production < "$key"
gh secret set PRERELEASE_SIGNING_KEY --repo "$repository" --env prerelease < "$prerelease_key"

# Releases are found through the second parent of their merge commit.
protect() {
    local name=$1 rules=$2 id
    id=$(gh api "repos/$repository/rulesets" --jq ".[] | select(.name == \"$name\") | .id")
    gh api -X "$([ -n "$id" ] && echo PUT || echo POST)" "repos/$repository/rulesets${id:+/$id}" \
        --silent --input - << JSON
{
  "name": "$name",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/heads/${name%% *}"], "exclude": [] } },
  "rules": [{ "type": "deletion" }, { "type": "non_fast_forward" }$rules]
}
JSON
}
protect "main release history" ', {
  "type": "pull_request",
  "parameters": {
    "allowed_merge_methods": ["merge"],
    "dismiss_stale_reviews_on_push": false,
    "require_code_owner_review": false,
    "require_last_push_approval": false,
    "required_approving_review_count": 0,
    "required_review_thread_resolution": false
  }
}'
# Pull requests are not enforced here, because Release merges main back by itself.
protect "develop history" ''

echo "Done. RELEASING.md describes how to make a release."
