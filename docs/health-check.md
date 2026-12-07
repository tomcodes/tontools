# Health Check

A diagnosis of the card. It runs by itself once the card is read, and again whenever the card changes; Home shows its
outcome on the Health Check entry ("All good", "N warnings", "N errors"). It never changes anything: each finding links
to the tool that fixes it.

![Health Check](images/health-check.png)

## What it looks at

- **Projects**: samples and wavetables a project uses that are not on the card (and where they play: "A02 track 5"),
  sounds a track plays by a number the project no longer holds, projects that cannot be read or lost files (a project
  saved while the Tonverk was switched off too soon), folders in `Projects` that are not projects, projects saved
  before firmware 1.5.0.
- **Multi-samples and presets**: samples they use that are missing, files that cannot be read.
- **Samples**: WAV files that cannot be read, files not at 48 kHz.
- **Junk**: files computers leave on the card, and Ableton Live's `.asd` files.

For each missing file, files of the same name elsewhere under `User` are listed ("same name at …"): usually the
sample was moved. [Relink Missing Files](relink.md) points the project at it.

## Reading the report

A few sentences sum the card up, then one card per project with something to fix (worst first), the card's files by
kind, and the **unused audio**: files under `User` that no project, multi-sample or preset uses. Unused means "never
loaded", not "junk": check before deleting anything.

The search field filters everything (paths, projects, where things play).
