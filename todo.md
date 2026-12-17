## Known Bugs
* Temperature calcs can overflow
* Freezes when tabbing out and then coming back to the game as it suddenly tries to do 1000 updates at once
* Using shift/ctrl modifiers and moving the mouse really fast can leave gaps in particle placement
* Electricity gets stuck with 1 particle of water in mid-air
* The UI bounding box extends a bit too far to the right

## Todo
* Visual for shift/ctrl modifiers
* Replace imgui for UI
* Replace noise with shaders
* WASM build
* Save/Load simulations as images
* Document particle state / replace magic numbers with constants

* GPU Compute based updates?
* Temperature transfer through empty cells?
* Physics?
    * It's been suggested to group all connected particles together
    * Inside the group, each particle performs celluar automata movement
    * Physics are run with each group acting was one body

## Release Procedure
Commits follow [Conventional Commits](https://www.conventionalcommits.org); release-plz derives the version and changelog from them.
1. Merge changes into master. A `feat`, `fix` or `perf` commit, or a breaking change, makes release-plz open or update a release PR that bumps Cargo.toml, Cargo.lock and CHANGELOG.md
2. Just before merging the release PR (release-plz regenerates it whenever master changes), commit to its branch:
    * Any edits to the new CHANGELOG.md entry
    * Another release element in flatpak/com.github.jms55.Sandbox.metainfo.xml
    * An updated flatpak/crate-sources.json
    * An updated flatpak/screenshot.png if needed
3. Merge the release PR. release-plz tags the commit and publishes the GitHub release
4. Update flathub repo

* Notes written by hand under `## [Unreleased]` in CHANGELOG.md become part of the next release entry
* The commit message check does not run on the release PR (GitHub does not trigger workflows for PRs opened by Actions)
