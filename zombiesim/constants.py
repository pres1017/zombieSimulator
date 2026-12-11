"""Enumerations shared across modules. Plain ints so they fit in numpy arrays."""
from __future__ import annotations

# ---------------------------------------------------------------- buildings
B_HOUSE = 0
B_APARTMENT = 1
B_FARMHOUSE = 2
B_CABIN = 3          # lake / island cabin
B_GROCERY = 4
B_STORE = 5          # general retail
B_PHARMACY = 6
B_GUNSHOP = 7
B_HOSPITAL = 8
B_CLINIC = 9
B_SCHOOL = 10
B_CHURCH = 11
B_OFFICE = 12
B_FACTORY = 13
B_DEPOT = 14         # wholesale food warehouse
B_SHERIFF = 15
B_FIRE = 16
B_GAS = 17
B_RESTAURANT = 18
B_RADIO = 19
B_MOTEL = 20
B_NURSING = 21
B_BUNKER = 22        # sealed space under another building
B_SHED = 23          # outbuilding, used to lock someone in
B_DOCK = 24          # marina / boat ramp

B_NAMES = {
    B_HOUSE: "house", B_APARTMENT: "apartment block", B_FARMHOUSE: "farm",
    B_CABIN: "cabin", B_GROCERY: "grocery store", B_STORE: "store",
    B_PHARMACY: "pharmacy", B_GUNSHOP: "gun shop", B_HOSPITAL: "hospital",
    B_CLINIC: "clinic", B_SCHOOL: "school", B_CHURCH: "church",
    B_OFFICE: "office", B_FACTORY: "factory", B_DEPOT: "food depot",
    B_SHERIFF: "sheriff's office", B_FIRE: "fire station", B_GAS: "gas station",
    B_RESTAURANT: "restaurant", B_RADIO: "radio station", B_MOTEL: "motel",
    B_NURSING: "nursing home", B_BUNKER: "bunker", B_SHED: "shed", B_DOCK: "boat dock",
}

RESIDENTIAL = (B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN, B_NURSING)

# ---------------------------------------------------------------- roads
R_INTERSTATE = 0
R_HIGHWAY = 1
R_COUNTY = 2
R_STREET = 3
R_TRACK = 4
R_NAMES = {R_INTERSTATE: "interstate", R_HIGHWAY: "highway", R_COUNTY: "county road",
           R_STREET: "street", R_TRACK: "farm track"}

# ---------------------------------------------------------------- jobs
J_NONE = 0
J_RETIRED = 1
J_STUDENT = 2
J_NURSE = 3
J_DOCTOR = 4
J_DEPUTY = 5
J_TRUCKER = 6
J_FARMER = 7
J_TEACHER = 8
J_CLERK = 9
J_MECHANIC = 10
J_FACTORY = 11
J_OFFICE = 12
J_GUNSHOP = 13
J_PHARMACIST = 14
J_DEPOT = 15
J_RADIO = 16
J_COOK = 17
J_FIREFIGHTER = 18
J_HOSPITAL_STAFF = 19
J_CAREGIVER = 20
J_WATER = 21
J_NAMES = {
    J_NONE: "unemployed", J_RETIRED: "retired", J_STUDENT: "student", J_NURSE: "nurse",
    J_DOCTOR: "doctor", J_DEPUTY: "sheriff's deputy", J_TRUCKER: "truck driver",
    J_FARMER: "farmer", J_TEACHER: "teacher", J_CLERK: "store clerk", J_MECHANIC: "mechanic",
    J_FACTORY: "factory worker", J_OFFICE: "office worker", J_GUNSHOP: "gun shop owner",
    J_PHARMACIST: "pharmacist", J_DEPOT: "warehouse worker", J_RADIO: "radio host",
    J_COOK: "cook", J_FIREFIGHTER: "firefighter", J_HOSPITAL_STAFF: "hospital orderly",
    J_CAREGIVER: "caregiver", J_WATER: "water plant operator",
}

# ---------------------------------------------------------------- human modes
M_INSIDE = 0
M_WALK = 1
M_VEHICLE = 2
M_ESCAPED = 3
M_DEAD = 4

# ---------------------------------------------------------------- human actions / options
A_ROUTINE = 0        # normal life, unaware of the outbreak
A_STAY = 1
A_FORTIFY = 2
A_REUNITE = 3
A_EVACUATE = 4
A_FLEE = 5
A_FIGHT = 6
A_HIDE = 7
A_FREEZE = 8
A_SCAVENGE = 9
A_SEEK_MEDICAL = 10
A_SEEK_SAFE = 11
A_GO_RURAL = 12
A_HELP = 13
A_JOIN = 14
A_FORAGE = 15
A_LURE = 16
A_OFFROAD = 17
A_ABANDON_CAR = 18
A_WAIT_CAR = 19
A_ISOLATE = 20
A_CONCEAL = 21
A_CONFESS = 22
A_FOLLOW = 23
A_LEAVE_GROUP = 24
A_RAID = 25
A_BUNKER = 26
A_TREAT = 27         # medic treating someone
A_HARVEST = 28       # run loud farm machinery for food
A_GUARD = 29         # deputy roadblock / enclave patrol
A_RESCUE = 30        # go and get someone who called for help
A_ERRAND = 31        # fetch water, food or medicine for others and bring it back (intents.py)
A_APPROACH = 32      # go up to one of the dead: to help a hurt man, hold a madman down, reach a turned wife (know.py)

A_NAMES = {
    A_ROUTINE: "routine", A_STAY: "stay", A_FORTIFY: "fortify", A_REUNITE: "reunite",
    A_EVACUATE: "evacuate", A_FLEE: "flee", A_FIGHT: "fight", A_HIDE: "hide",
    A_FREEZE: "freeze", A_SCAVENGE: "scavenge", A_SEEK_MEDICAL: "seek_medical",
    A_SEEK_SAFE: "seek_safe_place", A_GO_RURAL: "go_rural", A_HELP: "help_others",
    A_JOIN: "seek_others", A_FORAGE: "forage", A_LURE: "lure", A_OFFROAD: "offroad",
    A_ABANDON_CAR: "abandon_car", A_WAIT_CAR: "wait_in_car", A_ISOLATE: "isolate_self",
    A_CONCEAL: "conceal_bite", A_CONFESS: "confess_bite", A_FOLLOW: "follow_leader",
    A_LEAVE_GROUP: "leave_group", A_RAID: "raid", A_BUNKER: "go_to_bunker",
    A_TREAT: "treat", A_HARVEST: "harvest", A_GUARD: "guard", A_RESCUE: "rescue",
    A_ERRAND: "errand", A_APPROACH: "approach",
}

# actions that keep the person quiet indoors
QUIET_ACTIONS = (A_STAY, A_HIDE, A_FREEZE, A_ISOLATE, A_BUNKER, A_CONCEAL)

# ---------------------------------------------------------------- zombies
Z_IDLE = 0
Z_SEEK = 1       # walking to a remembered sound
Z_PURSUE = 2     # chasing a seen human
Z_DRIFT = 3      # flocking with neighbors
Z_PRESS = 4      # pushing on a building
Z_INSIDE = 5     # inside a building
Z_CONTAINED = 6  # locked in somewhere

# ---------------------------------------------------------------- death causes
D_NONE = 0
D_TURNED = 1
D_KILLED = 2
D_STARVED = 3
D_THIRST = 4
D_WOUND = 5
D_ILLNESS = 6
D_CRASH = 7
D_HUMAN = 8
D_NAMES = {D_NONE: "alive", D_TURNED: "turned", D_KILLED: "killed by the undead",
           D_STARVED: "starved", D_THIRST: "dehydration", D_WOUND: "infected wound",
           D_ILLNESS: "untreated illness", D_CRASH: "car crash", D_HUMAN: "killed by the living"}

# ---------------------------------------------------------------- vehicles
V_CAR = 0
V_PICKUP = 1
V_SEMI = 2
V_PARKED = 0
V_MOVING = 1
V_STUCK = 2
V_OFFROAD = 3
V_ABANDONED = 4
V_CRASHED = 5
V_EXITED = 6

MINUTES_PER_DAY = 1440
