# B3b.3 sample families (fixed seeds)

One household per map, seed 1, chosen by the review sampler (`zsim population --describe 12`, its
two-guardian pick) and described with `--households`. Each block shows the roster with family
ties, the weekly plan (jobs, school, who looks after each child), then the start at Friday 20:00
and at Wednesday 10:30: where each person is and why, the floor, sleep, distance from home, the
adult responsible for each child at that minute, the cars and the home's stocks. Regenerate with
`python3 tools/phase3/cast_seeds.py --out DIR` (release build); this file is that run's
"Sample families" section at the PR head.

### small, seed 1, household 3508

```
Household 3508 (two_guardians, building 3538):
  Cole Doss, 49 M: partner of Savannah; parent of Nikola; parent of Ethan
  Savannah Henry, 47 F: partner of Cole; parent of Nikola; parent of Ethan
  Nikola Doss, 15 M: child of Cole; child of Savannah; sibling of Ethan
  Ethan Doss, 10 M: child of Cole; child of Savannah; sibling of Nikola
Household 3508 (two_guardians, farmhouse 3538):
  Cole Doss, 49 M: teacher at Kemper School (37), Mon-Fri 7:15-16:00
  Savannah Henry, 47 F: tradesperson on the road, Mon-Fri 7:00-16:00
  Nikola Doss, 15 M: student at Ashford High School (15) | cared for by Cole Doss (household) 70h
  Ethan Doss, 10 M: student at Ashford Middle School (16); extended care 7:15-7:45 at Ashford Middle School (16); extended care 15:15-16:00 at Ashford Middle School (16) | cared for by Cole Doss (household) 124h, Josiah McLane (school) 43h
Household 3508 (two_guardians) at building #3538, start Fri 20:00
  #9825 Cole Doss, 49 M, teacher: home at building #3538 floor 0 (0.0 km from home); nerve 5.1 fitness 6.5 90 kg
     partner of #9826, parent of #9827, parent of #9828
  #9826 Savannah Henry, 47 F, tradesperson: home at building #3538 floor 0 (0.0 km from home); nerve 4.0 fitness 4.4 54 kg
     partner of #9825, parent of #9827, parent of #9828
  #9827 Nikola Doss, 15 M, student: home at building #3538 floor 0 (0.0 km from home); nerve 3.9 fitness 9.2 50 kg
     child of #9825, child of #9826, sibling of #9828
  #9828 Ethan Doss, 10 M, student: home at building #3538 floor 0 (0.0 km from home); nerve 3.3 fitness 7.4 40 kg
     child of #9825, child of #9826, sibling of #9827
     in the care of #9825 (household) at building #3538
  pickup owned by #9825: parked at home
  car owned by #9826: parked at home
  home: 109 person-days of food, 0 gun(s) and 0 rounds, dog no, radio yes, 0 days of chronic meds

Household 3508 (two_guardians) at building #3538, start Wed 10:30
  #9825 Cole Doss, 49 M, teacher: work at Kemper School (#37) floor 1 (8.2 km from home); nerve 5.1 fitness 6.5 90 kg
     partner of #9826, parent of #9827, parent of #9828
  #9826 Savannah Henry, 47 F, tradesperson: on the road (5.0 km from home); nerve 4.0 fitness 4.4 54 kg
     partner of #9825, parent of #9827, parent of #9828
  #9827 Nikola Doss, 15 M, student: school at Ashford High School (#15) floor 0 (8.8 km from home); nerve 3.9 fitness 9.2 50 kg
     child of #9825, child of #9826, sibling of #9828
  #9828 Ethan Doss, 10 M, student: school at Ashford Middle School (#16) floor 0 (8.0 km from home); nerve 3.3 fitness 7.4 40 kg
     child of #9825, child of #9826, sibling of #9827
     in the care of #9348 (school) at Ashford Middle School (#16)
  pickup owned by #9825: with #9825 at Kemper School (#37)
  car owned by #9826: on the road with #9826
  home: 109 person-days of food, 0 gun(s) and 0 rounds, dog no, radio yes, 0 days of chronic meds
```

### east, seed 1, household 1203

```
Household 1203 (two_guardians, building 2931):
  Zoe Sánchez, 48 F: partner of Angel; parent of Leslie; parent of Natalie
  Angel Sánchez, 46 M: partner of Zoe; parent of Leslie; parent of Natalie
  Leslie Sánchez, 22 M: child of Zoe; child of Angel; sibling of Natalie
  Natalie Sánchez, 6 F: child of Zoe; child of Angel; sibling of Leslie
Household 1203 (two_guardians, apartment 2931):
  Zoe Sánchez, 48 F: carer
  Angel Sánchez, 46 M: carer
  Leslie Sánchez, 22 M: tradesperson on the road, Mon-Fri 7:00-16:00
  Natalie Sánchez, 6 F: student at school 819 | cared for by Zoe Sánchez (household) 130h, Susan Shank (school) 37h
Household 1203 (two_guardians) at building #2931, start Fri 20:00
  #3367 Zoe Sánchez, 48 F, carer: home at building #2931 floor 0 (0.0 km from home); nerve 2.6 fitness 2.7 80 kg
     partner of #3368, parent of #3369, parent of #3370
  #3368 Angel Sánchez, 46 M, carer: home at building #2931 floor 0 (0.0 km from home); nerve 7.6 fitness 2.8 103 kg
     partner of #3367, parent of #3369, parent of #3370
  #3369 Leslie Sánchez, 22 M, tradesperson: home at building #2931 floor 0 (0.0 km from home); nerve 4.9 fitness 7.5 103 kg
     child of #3367, child of #3368, sibling of #3370
  #3370 Natalie Sánchez, 6 F, student: home at building #2931 floor 0, asleep (0.0 km from home); nerve 4.4 fitness 4.9 23 kg
     child of #3367, child of #3368, sibling of #3369
     in the care of #3367 (household) at building #2931
  car owned by #3367: parked at home
  car owned by #3368: parked at home
  home: 31 person-days of food, 0 gun(s) and 0 rounds, dog yes, radio no, 0 days of chronic meds

Household 1203 (two_guardians) at building #2931, start Wed 10:30
  #3367 Zoe Sánchez, 48 F, carer: home at building #2931 floor 0 (0.0 km from home); nerve 2.6 fitness 2.7 80 kg
     partner of #3368, parent of #3369, parent of #3370
  #3368 Angel Sánchez, 46 M, carer: home at building #2931 floor 0 (0.0 km from home); nerve 7.6 fitness 2.8 103 kg
     partner of #3367, parent of #3369, parent of #3370
  #3369 Leslie Sánchez, 22 M, tradesperson: on the road (2.3 km from home); nerve 4.9 fitness 7.5 103 kg
     child of #3367, child of #3368, sibling of #3370
  #3370 Natalie Sánchez, 6 F, student: school at building #819 floor 0 (15.2 km from home); nerve 4.4 fitness 4.9 23 kg
     child of #3367, child of #3368, sibling of #3369
     in the care of #3378 (school) at building #819
  car owned by #3367: on the road with #3369
  car owned by #3368: parked at home
  home: 31 person-days of food, 0 gun(s) and 0 rounds, dog yes, radio no, 0 days of chronic meds
```

### navarro, seed 1, household 13021

```
Household 13021 (two_guardians, building 16742):
  William Kingsley, 49 M: partner of Ryan; parent of Teresa; parent of Julie
  Ryan Judd-Kingsley, 46 M: partner of William; parent of Teresa; parent of Julie
  Teresa Kingsley, 22 F: child of William; child of Ryan; sibling of Julie
  Julie Kingsley, 10 F: child of William; child of Ryan; sibling of Teresa
Household 13021 (two_guardians, apartment 16742):
  William Kingsley, 49 M: carer
  Ryan Judd-Kingsley, 46 M: carer
  Teresa Kingsley, 22 F: seeking work
  Julie Kingsley, 10 F: student at Rice Intermediate Middle School (31092) | cared for by William Kingsley (household) 130h, Judy Canady (school) 37h
Household 13021 (two_guardians) at building #16742, start Fri 20:00
  #36472 William Kingsley, 49 M, carer: home at building #16742 floor 0 (0.0 km from home); nerve 6.2 fitness 5.6 97 kg
     partner of #36473, parent of #36474, parent of #36475
  #36473 Ryan Judd-Kingsley, 46 M, carer: home at building #16742 floor 0 (0.0 km from home); nerve 5.9 fitness 4.1 76 kg
     partner of #36472, parent of #36474, parent of #36475
  #36474 Teresa Kingsley, 22 F, seeking_work: home at building #16742 floor 0 (0.0 km from home); nerve 5.0 fitness 8.2 61 kg
     child of #36472, child of #36473, sibling of #36475
  #36475 Julie Kingsley, 10 F, student: home at building #16742 floor 0 (0.0 km from home); nerve 5.1 fitness 5.0 35 kg
     child of #36472, child of #36473, sibling of #36474
     in the care of #36472 (household) at building #16742
  car owned by #36472: parked at home
  home: 19 person-days of food, 1 gun(s) and 1069 rounds, dog yes, radio yes, 0 days of chronic meds

Household 13021 (two_guardians) at building #16742, start Wed 10:30
  #36472 William Kingsley, 49 M, carer: home at building #16742 floor 0 (0.0 km from home); nerve 6.2 fitness 5.6 97 kg
     partner of #36473, parent of #36474, parent of #36475
  #36473 Ryan Judd-Kingsley, 46 M, carer: home at building #16742 floor 0 (0.0 km from home); nerve 5.9 fitness 4.1 76 kg
     partner of #36472, parent of #36474, parent of #36475
  #36474 Teresa Kingsley, 22 F, seeking_work: home at building #16742 floor 0 (0.0 km from home); nerve 5.0 fitness 8.2 61 kg
     child of #36472, child of #36473, sibling of #36475
  #36475 Julie Kingsley, 10 F, student: school at Rice Intermediate Middle School (#31092) floor 0 (2.4 km from home); nerve 5.1 fitness 5.0 35 kg
     child of #36472, child of #36473, sibling of #36474
     in the care of #39688 (school) at Rice Intermediate Middle School (#31092)
  car owned by #36472: parked at home
  home: 19 person-days of food, 1 gun(s) and 1069 rounds, dog yes, radio yes, 0 days of chronic meds
```
