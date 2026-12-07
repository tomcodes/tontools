# Backup

Mirrors the whole card into one folder on your computer, with the same layout: `User`, `Elektron`, the Tonverk's
hidden system folder, everything.

![Backup](images/backup.png)

- The same folder is used every time: only the files that changed are copied, so later backups are quick.
- Before copying, a preview lists what will be copied (new and modified files, as a folder tree) and the files that are
  in the backup but no longer on the card.
- Files gone from the card are **kept** in the backup, unless you tick the box to delete them for that run.
- A project on the card that lost files (saved while the Tonverk was switched off too soon) never overwrites a whole
  copy of it already in the backup.
- Files computers leave behind are skipped. Copies keep their dates.

Cancel stops between two files.

To put a backup back, copy its content to the card with your file manager (a Restore tool is planned).
