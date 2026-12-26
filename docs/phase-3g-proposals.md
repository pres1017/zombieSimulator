# Four proposals for 3G, from watching the fights

Written for Preston's review of the combat footage (26 December 2026). **All four are [built](phase-3g.md).** Each changes
what happens in a run, so each was his to decide. "Today" below means engine 5, before 3G. All four come from what he saw in films 41 to 53; the numbers are
from [the trace around film 41](phase-3f/undead-41.txt) and the code named below.

**Decided by Preston, 26 December 2026.** 3G begins with how the undead perceive, choose and remember, and with what a
shot does to those around (4 and 3 below), with film 41 as the benchmark; then grabs and guns at arm's length (1 and
2), obstacles, crowds, and what survivors decide. **He overrides proposal 4 in one point: whoever is bitten stays
somebody to go for until they die or rise.** So where it says below that the bitten are passed over from the start, that
is not what is to be built; the rest of 4 stands.

| | What he saw | What the engine does today |
| --- | --- | --- |
| 1 | Guns fired while held | Nobody is ever held. A grab is settled at once |
| 2 | Firing at arm's length looks easy | It is: a lunge does not disturb the shot |
| 3 | Zombies ignore the shooter | Most of them cannot hear while they are after somebody |
| 4 | They do not go for the nearest | They look for the nearest every tick, but the bitten and their own last fight mislead them |

## 1. Being held

**Today** (`encounter.rs`, `fight`). Everybody within 30 m is in the fight, for four rounds a tick. In each round every
undead that still stands lunges once. A lunge that fails is over. One that lands is, in the same instant, pulled off by
somebody free, or bites, scratches or kills. Whoever was bitten or scratched is out of that fight. So there is no state
"held": the long clinch in the earlier films was the playback's invention, and it is gone.

**Proposal.** A lunge that lands takes hold. While somebody is held they can break free (strength, weight, nerve, how
many hold them), shove, strike with the butt of the gun, or be pulled off by somebody beside them. If none of that
works in a round, the teeth follow.

**Expected.** Fights last longer and turn on helpers: fewer bitten where people stand together, more where one is alone
against several. The number of infections moves, so the severities have to be measured again.

## 2. Guns at arm's length

**Today.** Being lunged at does not change the aim, the rate of fire or what somebody chooses to do. A rifle is as good
at one meter as at fifteen.

**Proposal** (needs 1). Held: no aimed shot. A handgun may be fired against the body, seldom and with a risk to others
beside them; a long gun only strikes or fends off. Lunged at but not held: aim worse and slower for that round. Fighters
with a gun try to keep some distance and give way if there is room.

**Expected.** Guns lose value once the undead are close, blades and blunt weapons gain. Defending a door or a window
matters more. Lone shooters die more often, volleys at a distance stay as they are.

## 3. What a shot does to those around

**Today** (`undead.rs`, `hearing`). Around film 41, of the 22 undead out of doors within 70 m:

- 19 stood 30 to 34 m away. Their own fight had just set them after somebody (see 4), and in that state they hear
  nothing. They then saw the bitten beside them first, dropped them, and stood idle. The next fight set them after
  somebody again. So it went for all four ticks looked at (20 minutes), with shots 17 to 34 m away in the first two.
- One stood 26 m away and idle. It ignored the first volley, since it still "listened" to an earlier noise as loud
  (0.97 against 1.00; a new sound must be 5% louder). It came one tick later, 46 m.
- Two more were on their way to an earlier noise. Both turned and came, 33 and 47 m in the first tick (film 54 follows
  one of them).
- Nobody can react in the tick of the shot itself, for shots are put into the sound field after the undead have moved.

**Proposal.** (a) Whoever is after somebody they do not see right now hears like everybody else. (b) A new noise is
weighed by how near and how sudden it is, not only against the loudest of the last hour. (c) Reactions are spread
over some seconds to minutes, by distance and by chance, and start in the tick of the shot.

**Expected.** Shooting becomes dangerous at once, not five to ten minutes later. Crowds follow gunfire and leave the
houses they besiege, so noise can also be used to draw them off. Probably more deaths among those who shoot, fewer in
sieges. This one changes the course of a run most.

## 4. Whom they go for

**Today.** By sight (35 m by day, 12 m by night) each looks every tick at the nearest four and takes the nearest it
notices. An example from the trace, step 320: undead 0 and 54 are after person 4872 and turn to 4873, right beside them. In
step 321 they drop 5628 (bitten since) for 3806, 3 m away. So a nearer person does win, by the engine's decision and
not only on screen. Three things spoil it:

- **The bitten.** They count as seen, and are dropped again in the same step because they are infected. One with a
  bitten person at its feet is blind for everybody behind them. That is why 19 of them stood still in film 41.
- **After a fight** all that are left go for the first survivor in the engine's list, not for the nearest they see.
- **In a fight** they are dealt out: the easiest to reach first, then one after another over all the rest, up to 30 m
  away. The picture shows them going to whom the engine gave them, which may not be the nearest.

**Proposal.** One rule for all three: the nearest living person it notices whom it would attack. Keep to that one until
another is clearly nearer (say by a third) for a moment. Lose somebody only after a while without sight or sound: then go to where they were last seen, look
about, and only then stand idle. The bitten are passed over from the start.

**Expected.** Undead near the bitten stay active, so places where many were just bitten become much more dangerous than
today. Clearer chases, and decoys work. Bites will rise, probably noticeably; severities have to be measured again.

## How each would be tested

- **The same run again.** New state (who holds whom, since when; reaction due at; last seen where and when) goes into the
  save, with a new `ENGINE_REV`. Same seed twice: same digest. Saved in the middle of a grab, a delay and a lost chase,
  and resumed: same as never stopped. One thread or many: the same. Watched or not: the same.
- **Small scenes with a known answer.** One undead between two people; one behind a bitten person; a crowd busy 30 m
  from a shot; one person held by one, two and three; a shooter with and without a helper.
- **Before and after** over eight seeds at each severity, as in [outbreak-severity.md](outbreak-severity.md): bitten,
  killed and put down a day, sieges, how many live on day 7 and 30.
- **Old saves** go on, but not to the same end.

**Order I would suggest:** 4, then 3, then 1 and 2 together. The first two are small and explain most of what looked
wrong. The last two change the fight itself. After each: measure, look at the same films again, then go on.
