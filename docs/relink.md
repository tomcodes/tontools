# Relink Missing Files

**Experimental**: not checked on the Tonverk yet. Back up the card first.

When a sample is moved or renamed on the card, the projects that use it can no longer find it. This tool lists every
project with missing samples or wavetables and points them at the right files.

![Relink Missing Files](images/relink.png)

- Each missing file starts on its likeliest file of the same name found on the card. Pick another one, "Choose a file
  on the card…", or "Leave it missing".
- Missing files that were in the same folder (the samples of a multi-sample, a pack) are grouped: pick the folder they
  are in now, each file takes its same-name file there.
- **Relink** asks you to confirm you have a backup, then writes the changes into each project.

Afterwards, open each project on the Tonverk and save it.

The project loaded on the Tonverk cannot be changed (the device would overwrite the change with its working copy):
load another project on the device first.
