# Help and mistakes

Every command on one screen, and a plain sentence for a wrong one.

## Sub-features

- `help-list` every command
- `help-version` the version
- `help-wrong` what cannot be done

## How to get to it (user POV)

- Type `skills-update help`, `-h` or `--help`.

## Driving it with drive

Preconditions: an empty home.

- **All of it.** 

  ```sh
  make empty
  skills-update help   # has "skills-update last" has "skills-update show NAME" has "--json" lines 9
  picture help
  skills-update --help   # lines 9
  skills-update -h   # lines 9
  skills-update --version   # first "skills-update 2."
  skills-update --fast   # exit 2 has "There is no --fast. skills-update help lists every command."
  skills-update last week   # exit 2 has "last stands alone."
  ```

## Gotchas

- `help` works without a home folder it can write to.
