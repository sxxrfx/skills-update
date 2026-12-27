----------------------------- MODULE NeverHalf -----------------------------
(* One skill, the tool that updates it, and two runs of skills-update (the daily job and one by hand). Anything can
   be killed between any two steps.

   One run of the checker goes through many worlds at once: the whole one, where every promise has to hold, and one
   for each guard, where that guard is taken out and some promise has to break. *)
EXTENDS Naturals, Sequences, TLC

CONSTANTS Runs, Kills, MostRuns, Worlds

Guards == <<"CopyFirst", "NoteAfterCopies", "Lock", "RecoverFirst", "EndLeftover", "NumberBeforeStart", "EndHelpers",
  "TimeLimit", "JudgeByDisk", "FillHoles", "AskSourceFirst", "UntriedIsFailed", "EditsSeenInCopy", "KeepEdits",
  "LookBeforePutBack", "PutListBack", "KeepWhatIsStuck", "RenameBeforeDelete">>

VARIABLES
  without,  \* the guard that is taken out in this world, or "nothing"
  kind,     \* "inplace": the tool writes the real folder. "staged": it only gets a copy.
  place,    \* the skill's folder
  list,     \* the tool's own list, which has to name the same version
  copy, listcopy, mark, job,          \* the copies, what the original was, and the note about them
  tool, at, says, noted, helper,      \* the tool's process, and what it started
  left,     \* an earlier update left half of the new version, and the tool takes that as it is
  refused,  \* the disk refused once to put the folder back
  reached,  \* whether the source could be reached in this run
  lock, pc, answer, count, kills, edited, stuck

vars == <<without, kind, place, list, copy, listcopy, mark, job, tool, at, says, noted, helper, left, refused, reached, lock, pc, answer, count, kills, edited, stuck>>

Has(guard) == guard # without
Whole == {"old", "new", "mine"}
\* One way to break a promise is enough, so a world without a guard is a smaller one.
Most(whole, broken) == IF without = "nothing" THEN whole ELSE broken

Init ==
  /\ without \in Worlds
  /\ kind \in {"inplace", "staged"} /\ place \in {"old", "new"} /\ list = place
  /\ copy = "none" /\ listcopy = "none" /\ mark = "none" /\ job = "none"
  /\ tool = "none" /\ at = 0 /\ says = "none" /\ noted = FALSE /\ helper = FALSE
  /\ left \in (IF kind = "inplace" THEN BOOLEAN ELSE {FALSE}) /\ refused = FALSE /\ reached = TRUE
  /\ lock = "free" /\ pc = [r \in Runs |-> "idle"] /\ answer = [r \in Runs |-> "none"]
  /\ count = 0 /\ kills = 0 /\ edited = FALSE /\ stuck = FALSE

Go(r, next) == pc' = [pc EXCEPT ![r] = next]
Disk == <<place, list, copy, listcopy, mark, job>>
Tool == <<tool, at, says, noted, helper>>
Same == <<kind, left, kills, edited>>
Rest == <<Same, refused>>

(* ---- putting things back, used after a failure and by the next run ---- *)
PlaceBack ==
  IF kind = "staged"
  THEN IF copy \in {mark, "mine"} /\ place = "new" /\ mark # "new"
       THEN place' = copy /\ copy' = place /\ UNCHANGED stuck
       ELSE UNCHANGED <<place, copy, stuck>>
  ELSE IF Has("LookBeforePutBack")
       THEN IF place = mark THEN UNCHANGED <<place, copy, stuck>>
            ELSE IF copy # mark THEN stuck' = TRUE /\ UNCHANGED <<place, copy>>
            ELSE place' = copy /\ copy' = place /\ UNCHANGED stuck
       ELSE place' = copy /\ copy' = place /\ UNCHANGED stuck
\* The copy stays then, with its note, and the answer names the skill.
Refuse(r) == ~refused /\ place # mark /\ refused' = TRUE /\ answer' = [answer EXCEPT ![r] = "stuck"] /\ UNCHANGED <<place, copy, stuck>>
ListBack ==
  IF listcopy = "none" THEN stuck' = TRUE /\ UNCHANGED list
  ELSE list' = (IF Has("PutListBack") THEN listcopy ELSE list) /\ UNCHANGED stuck

(* ---- one run ---- *)
Start(r) ==
  /\ pc[r] = "idle" /\ count < Most(MostRuns, 2) /\ count' = count + 1
  /\ IF Has("Lock") THEN lock = "free" /\ tool # "starting" ELSE TRUE
  /\ lock' = r /\ answer' = [answer EXCEPT ![r] = "none"]
  /\ Go(r, IF ~Has("RecoverFirst") THEN "look"
           ELSE IF job = "open" THEN "end leftover" ELSE "clear leftover")
  /\ UNCHANGED <<Disk, Tool, Rest, reached, stuck>>

EndLeftover(r) ==
  /\ pc[r] = "end leftover" /\ Go(r, "place back")
  /\ IF noted /\ Has("EndLeftover") THEN tool' = "none" /\ helper' = FALSE /\ UNCHANGED <<at, says, noted>> ELSE UNCHANGED Tool
  /\ UNCHANGED <<Disk, Rest, reached, lock, answer, count, stuck>>
RecoverPlace(r) ==
  /\ pc[r] = "place back"
  /\ \/ Go(r, "list back") /\ PlaceBack /\ UNCHANGED <<refused, answer>>
     \/ Go(r, "told") /\ Refuse(r)
  /\ UNCHANGED <<list, listcopy, mark, job, Tool, Same, reached, lock, count>>
RecoverList(r) ==
  /\ pc[r] = "list back" /\ Go(r, "rename leftover") /\ ListBack
  /\ UNCHANGED <<place, copy, listcopy, mark, job, Tool, Rest, reached, lock, answer, count>>
RenameLeftover(r) ==
  /\ pc[r] = "rename leftover" /\ Go(r, "clear leftover") /\ job' = "closed"
  /\ UNCHANGED <<place, list, copy, listcopy, mark, Tool, Rest, reached, lock, answer, count, stuck>>
ClearLeftover(r) ==
  /\ pc[r] = "clear leftover" /\ Go(r, "look")
  /\ job' = "none" /\ copy' = "none" /\ listcopy' = "none" /\ mark' = "none" /\ noted' = FALSE
  /\ UNCHANGED <<place, list, tool, at, says, helper, Rest, reached, lock, answer, count, stuck>>

(* The source is asked first. A fault of the program itself can end the lane before anything was tried. *)
Look(r) ==
  /\ pc[r] = "look" /\ reached' \in BOOLEAN
  /\ \/ place = "mine" /\ ~Has("EditsSeenInCopy") /\ Go(r, "told") /\ answer' = [answer EXCEPT ![r] = "edited"]
     \/ (place # "mine" \/ Has("EditsSeenInCopy")) /\ Go(r, IF Has("CopyFirst") THEN "copy" ELSE "start") /\ UNCHANGED answer
     \/ Go(r, "told") /\ answer' = [answer EXCEPT ![r] = IF Has("UntriedIsFailed") THEN "failed" ELSE "unchanged"]
  /\ UNCHANGED <<Disk, Tool, Rest, lock, count, stuck>>

Copy(r) ==
  /\ pc[r] = "copy" /\ Go(r, "copy list")
  /\ job' = (IF Has("NoteAfterCopies") THEN "making" ELSE "open") /\ mark' = place /\ copy' = place
  /\ UNCHANGED <<place, list, listcopy, Tool, Rest, reached, lock, answer, count, stuck>>
CopyList(r) ==
  /\ pc[r] = "copy list" /\ Go(r, "publish") /\ listcopy' = list
  /\ UNCHANGED <<place, list, copy, mark, job, Tool, Rest, reached, lock, answer, count, stuck>>
Publish(r) ==
  /\ pc[r] = "publish" /\ Go(r, "look for edits") /\ job' = "open"
  /\ UNCHANGED <<place, list, copy, listcopy, mark, Tool, Rest, reached, lock, answer, count, stuck>>
\* Edits are looked for in the copy. In the folder itself one could still be made before the copy is.
LookForEdits(r) ==
  /\ pc[r] = "look for edits"
  /\ IF copy = "mine" /\ Has("EditsSeenInCopy")
     THEN Go(r, "close") /\ answer' = [answer EXCEPT ![r] = "edited"]
     ELSE Go(r, "start") /\ UNCHANGED answer
  /\ UNCHANGED <<Disk, Tool, Rest, reached, lock, count, stuck>>

StartTool(r) ==
  /\ pc[r] = "start" /\ Go(r, IF Has("NumberBeforeStart") THEN "wait" ELSE "note number")
  /\ tool' = "starting" /\ at' = 0 /\ says' = "none" /\ UNCHANGED <<noted, helper>>
  /\ UNCHANGED <<Disk, Rest, reached, lock, answer, count, stuck>>
NoteNumber(r) ==
  /\ pc[r] = "note number" /\ Go(r, "wait") /\ noted' = TRUE
  /\ UNCHANGED <<Disk, tool, at, says, helper, Rest, reached, lock, answer, count, stuck>>

GiveUp(r) ==
  /\ pc[r] = "wait" /\ tool = "running" /\ Has("TimeLimit") /\ Go(r, "ended")
  /\ tool' = "none" /\ says' = "none" /\ helper' = FALSE /\ UNCHANGED <<at, noted>>
  /\ UNCHANGED <<Disk, Rest, reached, lock, answer, count, stuck>>
SeeEnd(r) ==
  /\ pc[r] = "wait" /\ tool = "none" /\ Go(r, "ended")
  /\ UNCHANGED <<Disk, Tool, Rest, reached, lock, answer, count, stuck>>
EndHelpers(r) ==
  /\ pc[r] = "ended" /\ Go(r, "judge")
  /\ helper' = (IF Has("EndHelpers") THEN FALSE ELSE helper)
  /\ UNCHANGED <<Disk, tool, at, says, noted, Rest, reached, lock, answer, count, stuck>>

Target == IF kind = "staged" THEN copy ELSE place
Verdict ==
  IF Has("AskSourceFirst") /\ ~reached THEN "failed"
  ELSE IF says \notin {"updated", "fine"} THEN "failed"
  ELSE IF ~Has("JudgeByDisk") THEN IF says = "fine" THEN "unchanged" ELSE "updated"
  ELSE IF says = "fine" THEN IF Target = mark /\ list = listcopy THEN "unchanged" ELSE "failed"
  ELSE IF list = "new" /\ mark # "new" /\ (Target = "new" \/ Target = "holes") THEN "updated" ELSE "failed"
Judge(r) ==
  /\ pc[r] = "judge" /\ answer' = [answer EXCEPT ![r] = Verdict]
  /\ Go(r, IF Verdict = "failed" THEN "undo place" ELSE IF Verdict = "updated" /\ kind = "staged" THEN "take" ELSE "close")
  \* What is missing in a version the tool took as it was is filled in from the source.
  /\ place' = (IF Verdict = "updated" /\ place = "holes" /\ Has("FillHoles") THEN "new" ELSE place)
  /\ UNCHANGED <<list, copy, listcopy, mark, job, Tool, Rest, reached, lock, count, stuck>>
UndoPlace(r) ==
  /\ pc[r] = "undo place" /\ Go(r, "undo list")
  /\ \/ PlaceBack /\ UNCHANGED <<refused, answer>>
     \/ Refuse(r)
  /\ UNCHANGED <<list, listcopy, mark, job, Tool, Same, reached, lock, count>>
UndoList(r) ==
  /\ pc[r] = "undo list" /\ Go(r, "close") /\ ListBack
  /\ UNCHANGED <<place, copy, listcopy, mark, job, Tool, Rest, reached, lock, answer, count>>
Take(r) ==
  /\ pc[r] = "take" /\ Go(r, "taken") /\ place' = copy /\ copy' = place
  /\ UNCHANGED <<list, listcopy, mark, job, Tool, Rest, reached, lock, answer, count, stuck>>
Taken(r) ==
  /\ pc[r] = "taken"
  /\ IF copy = mark \/ ~Has("KeepEdits") THEN Go(r, "close") /\ UNCHANGED answer
     ELSE Go(r, "undo place") /\ answer' = [answer EXCEPT ![r] = "edited"]
  /\ UNCHANGED <<Disk, Tool, Rest, reached, lock, count, stuck>>

Close(r) ==
  /\ pc[r] = "close" /\ Go(r, IF answer[r] = "stuck" /\ Has("KeepWhatIsStuck") THEN "told" ELSE "clear")
  /\ IF answer[r] = "stuck" /\ Has("KeepWhatIsStuck") THEN UNCHANGED <<copy, listcopy, job>>
     ELSE IF Has("RenameBeforeDelete") THEN job' = "closed" /\ UNCHANGED <<copy, listcopy>> ELSE copy' = "half" /\ listcopy' = "none" /\ UNCHANGED job
  /\ UNCHANGED <<place, list, mark, Tool, Rest, reached, lock, answer, count, stuck>>
Clear(r) ==
  /\ pc[r] = "clear" /\ Go(r, "told")
  /\ job' = "none" /\ copy' = "none" /\ listcopy' = "none" /\ mark' = "none" /\ noted' = FALSE
  /\ UNCHANGED <<place, list, tool, at, says, helper, Rest, reached, lock, answer, count, stuck>>
End(r) ==
  /\ pc[r] = "told" /\ Go(r, "idle") /\ lock' = "free"
  /\ UNCHANGED <<Disk, Tool, Rest, reached, answer, count, stuck>>

(* ---- the tool, which nobody can trust ---- *)
Write(value) == IF kind = "staged" THEN copy' = value /\ UNCHANGED place ELSE place' = value /\ UNCHANGED copy
NotTheTool == <<listcopy, mark, job, Rest, reached, lock, pc, answer, count, stuck>>
Begin ==
  /\ tool = "starting" /\ tool' = "running" /\ noted' = (noted \/ Has("NumberBeforeStart"))
  /\ UNCHANGED <<place, list, copy, at, says, helper, NotTheTool>>
ToolWrites ==
  /\ tool = "running" /\ at < 4 /\ at' = at + 1 /\ (at = 0 => reached /\ Target # "new")
  /\ CASE at = 0 -> Write("half") /\ UNCHANGED list
       [] at = 1 -> Write(IF left THEN "holes" ELSE "new") /\ UNCHANGED list
       [] at = 2 -> list' = "half" /\ UNCHANGED <<place, copy>>
       [] at = 3 -> list' = "new" /\ UNCHANGED <<place, copy>>
  /\ UNCHANGED <<tool, says, noted, helper, NotTheTool>>
ToolEnds ==
  /\ tool = "running" /\ tool' = "none"
  /\ \/ at = 4 /\ says' = "updated" /\ helper' \in BOOLEAN
     \/ at = 0 /\ says' \in {"fine", "updated"} /\ (reached => (Target = "new" \/ says' = "updated")) /\ UNCHANGED helper
     \/ says' \in {"failed", "none"} /\ helper' \in {helper, at > 0}
  /\ UNCHANGED <<place, list, copy, at, noted, NotTheTool>>
HelperWrites ==
  /\ helper /\ at' = at /\ Write("half")
  /\ UNCHANGED <<list, tool, says, noted, helper, NotTheTool>>

(* ---- the world ---- *)
Edit ==
  /\ kind = "staged" /\ place = "old" /\ ~edited /\ edited' = TRUE /\ place' = "mine"
  /\ UNCHANGED <<kind, left, refused, kills, list, copy, listcopy, mark, job, Tool, reached, lock, pc, answer, count, stuck>>
KillRun(r) ==
  /\ pc[r] # "idle" /\ kills < Most(Kills, 1) /\ kills' = kills + 1 /\ Go(r, "idle")
  /\ lock' = (IF lock = r THEN "free" ELSE lock)
  /\ \/ UNCHANGED Tool
     \/ tool' = "none" /\ helper' = FALSE /\ UNCHANGED <<at, says, noted>>
  /\ UNCHANGED <<Disk, kind, left, refused, edited, reached, answer, count, stuck>>

Step(r) ==
  \/ EndLeftover(r) \/ RecoverPlace(r) \/ RecoverList(r) \/ RenameLeftover(r) \/ ClearLeftover(r)
  \/ Look(r) \/ Copy(r) \/ CopyList(r) \/ Publish(r) \/ LookForEdits(r) \/ StartTool(r) \/ NoteNumber(r)
  \/ GiveUp(r) \/ SeeEnd(r) \/ EndHelpers(r) \/ Judge(r) \/ UndoPlace(r) \/ UndoList(r)
  \/ Take(r) \/ Taken(r) \/ Close(r) \/ Clear(r) \/ End(r)
Here(action) == action /\ UNCHANGED without
Next == Here(Begin \/ ToolWrites \/ ToolEnds \/ HelperWrites \/ Edit \/ \E r \in Runs : Start(r) \/ Step(r) \/ KillRun(r))
Spec == Init /\ [][Next]_vars /\ WF_vars(Here(Begin)) /\ \A r \in Runs : WF_vars(Here(Step(r)))

(* ---- the promises ---- *)
Quiet == tool = "none" /\ ~helper
Matches == place \in Whole /\ list \in {"old", "new"} /\ (place = "mine" \/ list = place)

\* At every moment a whole version is there, or a whole copy with a note that the next run follows.
NeverLost == place \in Whole \/ (job = "open" /\ copy = mark /\ mark \in Whole)
\* A skill that is updated through a copy is never half, not even for a moment.
StagedIsAlwaysWhole == kind = "staged" => place \in Whole
\* Once a run has looked after what the last one left, everything is whole and nobody writes any more.
WholeAfterLooking == \A r \in Runs : pc[r] = "look" => Matches /\ Quiet
\* What a run says is so when it says it.
SaysWhatIsSo == \A r \in Runs : pc[r] = "told" =>
  /\ Quiet /\ (Matches \/ answer[r] = "stuck")
  /\ answer[r] = "updated" => place = "new"
  /\ answer[r] = "unchanged" => reached /\ place = "new"
  /\ answer[r] = "edited" => place = "mine"
\* What the person changed is still theirs.
EditsStay == edited => "mine" \in {place, copy} /\ (pc = [r \in Runs |-> "idle"] /\ job = "none" => place = "mine")
NeverStuck == ~stuck
\* A run that waits always has something that is sure to happen.
NeverHangs == (\E r \in Runs : pc[r] # "idle") => ENABLED Here(Begin) \/ \E r \in Runs : ENABLED Here(Step(r))
EveryRunEnds == \A r \in Runs : (without = "nothing" /\ pc[r] # "idle") ~> pc[r] = "idle"

(* ---- all worlds in one run ---- *)
Broken ==
  CASE ~NeverLost -> "NeverLost"
    [] ~StagedIsAlwaysWhole -> "StagedIsAlwaysWhole"
    [] ~WholeAfterLooking -> "WholeAfterLooking"
    [] ~SaysWhatIsSo -> "SaysWhatIsSo"
    [] ~EditsStay -> "EditsStay"
    [] ~NeverStuck -> "NeverStuck"
    [] without # "nothing" /\ ~NeverHangs -> "NeverHangs"  \* the whole world has EveryRunEnds, which says more
    [] OTHER -> "nothing"
Number == CHOOSE n \in 1..Len(Guards) : Guards[n] = without
ASSUME \A n \in 1..Len(Guards) : TLCSet(n, FALSE)
\* The first broken promise of a world without a guard is written down, and that world ends there.
OnlyWithoutAGuard ==
  Broken = "nothing" \/ (without # "nothing" /\ (TLCGet(Number) \/ (PrintT(<<without, Broken>>) /\ TLCSet(Number, TRUE))))
StillWhole == without = "nothing" \/ ~TLCGet(Number)
=============================================================================
