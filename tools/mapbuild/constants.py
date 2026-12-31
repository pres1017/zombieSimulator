"""What a map is made of: the kinds of building and road, by the numbers the engine knows them by,
what each kind starts out as, and the columns of the building table. The engine has the same numbers
written out where it uses them (rust/sim-core/src/geo/worldgen.rs): change them in both."""
from __future__ import annotations

import numpy as np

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

# ---------------------------------------------------------------- defaults
SPEED = {R_INTERSTATE: 31.0, R_HIGHWAY: 25.0, R_COUNTY: 20.0, R_STREET: 11.0, R_TRACK: 7.0}
LANES = {R_INTERSTATE: 2, R_HIGHWAY: 1, R_COUNTY: 1, R_STREET: 1, R_TRACK: 1}

# type: (capacity, floors, barricade hp, holding capacity in zombies)
BSPEC = {
    B_HOUSE: (6, 1, 60, 10), B_APARTMENT: (60, 3, 90, 30), B_FARMHOUSE: (8, 1, 70, 12),
    B_CABIN: (6, 1, 40, 8), B_GROCERY: (80, 1, 80, 30), B_STORE: (40, 1, 60, 20),
    B_PHARMACY: (30, 1, 70, 20), B_GUNSHOP: (25, 2, 1100, 320), B_HOSPITAL: (420, 4, 200, 90),
    B_CLINIC: (40, 1, 80, 25), B_SCHOOL: (600, 2, 120, 40), B_CHURCH: (200, 1, 80, 30),
    B_OFFICE: (60, 2, 80, 25), B_FACTORY: (300, 1, 150, 60), B_DEPOT: (420, 1, 900, 1100),
    B_SHERIFF: (60, 2, 260, 90), B_FIRE: (30, 1, 150, 40), B_GAS: (15, 1, 40, 12),
    B_RESTAURANT: (80, 1, 60, 20), B_RADIO: (20, 2, 120, 30), B_MOTEL: (80, 2, 60, 20),
    B_NURSING: (120, 1, 80, 25), B_BUNKER: (6, 1, 1e9, 1e9), B_SHED: (2, 1, 50, 6),
    B_DOCK: (10, 1, 20, 5),
}

B_COLUMNS = {
    # name: (dtype, default)
    "type": (np.int8, 0), "x": (np.float32, 0.0), "y": (np.float32, 0.0), "cap": (np.int32, 0),
    "floors": (np.int8, 1), "hp": (np.float32, 0.0), "hold": (np.float32, 0.0), "town": (np.int16, -1),
    "node": (np.int32, -1), "food": (np.float32, 0.0), "water": (np.float32, 0.0),
    "meds": (np.float32, 0.0), "chronic": (np.float32, 0.0), "ammo": (np.float32, 0.0),
    "guns": (np.int16, 0), "fuel": (np.float32, 0.0), "well": (np.bool_, False),
    "stove": (np.bool_, False), "hens": (np.int16, 0), "crop": (np.float32, 0.0),
    "combine": (np.bool_, False), "generator": (np.int8, 0), "gen_fuel": (np.float32, 0.0),
    "fenced": (np.bool_, False), "floodlight": (np.bool_, False), "radio": (np.int8, 0),
    "boats": (np.int8, 0), "parent": (np.int32, -1), "child": (np.int32, -1),
    "island": (np.bool_, False), "dogs": (np.int8, 0), "lakeside": (np.bool_, False),
    "core": (np.bool_, False),
}
