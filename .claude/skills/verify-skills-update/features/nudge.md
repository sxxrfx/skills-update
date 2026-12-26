# One line in a new terminal

Quiet unless something needs the user.

## Sub-features

- `nudge-quiet` nothing to say, or nothing the user can do
- `nudge-one` one that needs the user
- `nudge-days` a failure that lasts three days

## How to get to it (user POV)

- Put `skills-update nudge` in `~/.zshrc` and open a terminal.

## Driving it with drive

Preconditions: the usual home.

- **Quiet.** 

  ```sh
  make
  skills-update nudge   # nothing
  calm
  skills-update --daily   # nothing
  skills-update nudge   # nothing
  ```

- **A password.** 

  ```sh
  make
  skills-update --daily   # exit 1 nothing
  skills-update nudge   # has "team-handbook could not be updated. skills-update last" lines 1
  picture nudge
  ```

- **Three days.** A server that is away for a day needs nobody. On the third day it does.

  ```sh
  make empty
  add gemini map-maker 1.0.0 2.0.0
  rule "gemini => fail connect ETIMEDOUT 203.0.113.7:443"
  skills-update --daily   # exit 1 nothing
  skills-update nudge   # nothing
  days-ago 1
  skills-update --daily   # exit 1 nothing
  days-ago 1
  skills-update --daily   # exit 1 nothing
  skills-update nudge   # has "map-maker could not be updated."
  skills-update last   # exit 1 has "It has failed 3 days in a row."
  ```

## Gotchas

- It starts in a few milliseconds and calls no tool.
