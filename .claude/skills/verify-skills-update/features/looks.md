# Color, width and pipes

Readable without color, in 40 columns, in a file, and in light and dark.

## Sub-features

- `looks-no-color` `NO_COLOR`, a dumb terminal
- `looks-basic` a terminal with 16 or 256 colors
- `looks-narrow` 40 columns
- `looks-pipe` plain text, no cuts

## How to get to it (user POV)

- Set `NO_COLOR`, make the window narrow, or send it to a file.

## Driving it with drive

Preconditions: the usual home after a run.

- **Without color.** 

  ```sh
  make
  skills-update   # exit 1
  NO_COLOR=1 skills-update last   # exit 1 first "2 failed" plain
  picture plain
  TERM=dumb COLORTERM= skills-update last   # exit 1 plain first "2 failed"
  ```

- **Fewer colors.** 

  ```sh
  COLORTERM= TERM=xterm-256color skills-update last   # exit 1 first " 2 failed"
  picture colors-256
  COLORTERM= TERM=xterm skills-update last   # exit 1 first " 2 failed"
  picture colors-16
  ```

- **Narrow.** No line is wider than the window, and no command is broken in two.

  ```sh
  COLS=40 skills-update last   # exit 1 widest 40 has "gh auth login" has "Its server did not answer."
  picture narrow
  COLS=40 skills-update all   # widest 40
  picture narrow-all
  COLS=40 skills-update show sql-coach   # widest 40
  COLS=40 skills-update daily 10:00   # widest 40
  COLS=40 skills-update help   # widest 40
  picture narrow-help
  ```

- **Into a pipe.** 

  ```sh
  skills-update last | cat   # exit 1 plain first "2 failed" has "team-handbook   GitHub asked for a password. gh auth login"
  skills-update all | cat   # plain
  ```

## Gotchas

- Every picture shows a dark and a light terminal side by side, from the same bytes.
