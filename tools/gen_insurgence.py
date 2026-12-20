#!/usr/bin/env python3
"""Writes the Insurgence faction: assets/data/factions/insurgence.json plus its texts in assets/lang/{en,uk}.json.

    python3 tools/gen_insurgence.py

The roster lives in this file (stats, English and Ukrainian texts); run it again after changing anything here. Texts of
other units are never touched: only `units.<id>` of Insurgence units and the weapons they add are written."""
import json, os, re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
UNITS = []   # unit dicts in order
TEXT = {}    # id -> (name_en, name_uk, desc_en, desc_uk)
REMOVED = ["gunner"]  # roster cuts: their texts are deleted
WEAPON_UK = {}  # weapon name -> Ukrainian name


def slug(s):
    return re.sub(r"_+", "_", re.sub(r"[^a-z0-9]+", "_", s.lower())).strip("_")


# People with a high-detail model (art/people_hd.py, `<name>_hd`): shown at high building detail, the blocky one below it.
HD_PEOPLE = {"leader", "militia", "organizer", "rpg", "marksman", "manpads", "mortar_team", "quad_pilot", "fpv_pilot"}


def mdl(id, scale=1.0, mesh=None, **extra):
    m = mesh or id
    d = {"mesh": f"models/{m}.glb", "albedo": f"models/{m}_albedo.png", "team_mask": f"models/{m}_team.png", "scale": scale, "brightness": 1.0}
    if m in HD_PEOPLE:
        d.update({"mesh": f"models/{m}_hd.glb", "albedo": f"models/{m}_hd_albedo.png", "team_mask": f"models/{m}_hd_team.png",
                  "mesh_low": f"models/{m}.glb", "albedo_low": f"models/{m}_albedo.png", "team_mask_low": f"models/{m}_team.png"})
    d.update(extra)
    return d


def add(id, texts, **f):
    """f: JSON fields. `model` defaults to our own model of the same id; `portrait` to icons/units/<id>.png."""
    u = {"id": id, "name": texts[0], "desc": texts[2]}
    TEXT[id] = texts
    model = f.pop("model", None)
    u.update(f)
    u["model"] = model or mdl(id)
    if "portrait" not in u and not u.get("spawned_noportrait"):
        u["portrait"] = f"icons/units/{id}.png"
    u.pop("spawned_noportrait", None)
    UNITS.append(u)
    return u


def weapon(name, uk, **w):
    WEAPON_UK[name] = uk
    d = {"name": name}
    d.update(w)
    return d


INF_TURRET = {"yaw_speed": 180, "pitch_speed": 180, "yaw_bone": "Torso", "pitch_bone": "Arm", "muzzle_bone": "Muzzle"}
VEH_TURRET = lambda ys=90, ps=60: {"yaw_speed": ys, "pitch_speed": ps, "yaw_bone": "Turret", "pitch_bone": "Turret_Barrel", "muzzle_bone": "Turret_Muzzle"}
WALK = {"kind": "land", "reverse": 2.0, "accel": 5.0, "turn": 150}


def infantry(id, texts, tier, hp, cost, speed, weapons=(), icon=("bot", []), size=(0.7, 1.0, 0.7), **extra):
    f = dict(
        stealth=3, assault=extra.pop("assault", 6), categories=["infantry"] + extra.pop("cats", []), tier=tier, hp=hp, regen=extra.pop("regen", 0.8), armor="Light",
        cost={"mass": cost[0], "energy": cost[1], "time": cost[2]}, size=list(size), hit_box=[0.5, 0.95, 0.45], icon={"shape": icon[0], "glyphs": icon[1]},
        built_by="land", move=dict(WALK, speed=speed), vision=40, spot_time=9, spot_time_moving=1.5, weapons=list(weapons), seize_factories=True,
        wreck=False,
    )
    f.update(extra)
    return add(id, texts, **f)


TROOPER_BINOCULARS = {"range": 140, "angle": 20, "turn": 40, "scan": 60}


def rifle_turret():
    return dict(INF_TURRET)


# ----------------------------------------------------------------------------------------------------- people
add("leader", ("Resistance Leader", "Лідер опору",
               "Leads the uprising on foot, with a rifle and a car waiting beside. Fits out buildings, builds slums and barricades. Losing the leader does not end the fight: the Insurgence goes on until it has nothing left.",
               "Веде повстання пішки, з гвинтівкою й машиною поруч. Облаштовує будівлі, зводить халупи й барикади. Втрата лідера не кінець бою: Спротив воює, доки в нього щось лишається."),
    cargo=1, categories=["infantry"], stealth=3, assault=12, tier=1, hp=2500, regen=1.5, armor="Commander", cost={"mass": 400, "energy": 4000, "time": 1500},
    size=[0.8, 1.05, 0.8], hit_box=[0.55, 1.0, 0.5], icon={"shape": "commander", "glyphs": []},
    move=dict(WALK, speed=4.6), vision=45, spot_time=8, spot_time_moving=1.5,
    eco={"mass": 1, "energy": 15, "store_mass": 650, "store_energy": 3000},
    build={"rate": 30, "range": 7, "categories": ["structure", "convert", "fortification"], "tier": 2, "revive": True, "revive_speed": 4.0, "revive_bonus": 0.5},
    weapons=[weapon("Leader's Carbine", "Карабін лідера", prefer="infantry", damage=4, range=20, reload=0.3, speed=45, kind="direct", damage_type="SmallArms", spread=0.4, turret=rifle_turret())],
    wreck=False)

infantry("militia", ("Militiaman", "Ополченець", "Volunteer with an assault rifle. Cheaper and tougher than any machine soldier, and there are always more of them. Takes cover in buildings and fields.",
                     "Доброволець зі штурмовою гвинтівкою. Дешевший і витриваліший за будь-якого машинного солдата, і їх завжди більше. Ховається в будівлях і окопах."),
         1, 85, (38, 280, 90), 4.8, icon=("bot", ["plus"]), binoculars=TROOPER_BINOCULARS,
         weapons=[weapon("Assault Rifle", "Штурмова гвинтівка", prefer="infantry", damage=3.4, range=16.5, reload=0.3, speed=40, kind="direct", damage_type="SmallArms", spread=0.5, turret=rifle_turret())])
infantry("organizer", ("Organizer", "Організатор", "Local organizer: fits out neutral and own buildings for the cause (workshops, generators, hangars), builds slums, barricades and nests. Slow, but a house converted costs a fraction of a house built. Like every engineer of the movement, brings wrecks back to life fast and cheap (right-click a wreck, or J and drag a circle).",
                       "Місцевий організатор: облаштовує нейтральні й свої будівлі під потреби руху (майстерні, генератори, ангари), зводить халупи, барикади й гнізда. Повільний, але переобладнати будинок набагато дешевше, ніж звести новий. Як і кожен інженер руху, швидко й дешево оживляє уламки (ПКМ по уламку або J і коло)."),
         1, 90, (50, 250, 240), 4.2, icon=("bot", ["eng"]), regen=0.6, assault=3,
         eco={"store_mass": 10}, build={"rate": 8, "range": 5, "categories": ["structure", "convert", "fortification"], "tier": 1, "revive": True, "revive_speed": 4.0, "revive_bonus": 0.5}, cats=[],
         weapons=[weapon("Pistol", "Пістолет", prefer="infantry", damage=2, range=10, reload=0.5, speed=30, kind="direct", damage_type="SmallArms", spread=0.8, turret=rifle_turret())])
infantry("foreman", ("Foreman", "Бригадир", "Experienced builder: faster, and able to fit out the bigger buildings (tier 2 conversions).",
                     "Досвідчений будівельник: швидший, і може облаштовувати більші будівлі (переобладнання 2 рівня)."),
         2, 110, (110, 700, 450), 4.2, icon=("bot", ["eng"]), regen=0.6, assault=3, model=mdl("organizer", 1.0, "organizer"),
         eco={"store_mass": 20}, build={"rate": 15, "range": 6, "categories": ["structure", "convert", "fortification"], "tier": 2, "revive": True, "revive_speed": 4.0, "revive_bonus": 0.5},
         weapons=[weapon("Pistol", "Пістолет", prefer="infantry", damage=2, range=10, reload=0.5, speed=30, kind="direct", damage_type="SmallArms", spread=0.8, turret=rifle_turret())])
infantry("master_builder", ("Master Builder", "Майстер-будівельник", "The best organizer the movement has: the fastest builder, and the only one who can fit out the biggest buildings (tier 3 conversions).",
                            "Найкращий організатор руху: найшвидший будівельник, єдиний, хто може облаштовувати найбільші будівлі (переобладнання 3 рівня)."),
         3, 130, (220, 1500, 800), 4.2, icon=("bot", ["eng"]), regen=0.6, assault=3, model=mdl("organizer", 1.0, "organizer"),
         eco={"store_mass": 30}, build={"rate": 24, "range": 7, "categories": ["structure", "convert", "fortification"], "tier": 3, "revive": True, "revive_speed": 4.0, "revive_bonus": 0.5},
         weapons=[weapon("Pistol", "Пістолет", prefer="infantry", damage=2, range=10, reload=0.5, speed=30, kind="direct", damage_type="SmallArms", spread=0.8, turret=rifle_turret())])
infantry("rpg", ("RPG Fighter", "Гранатометник", "Infantry with a rocket-propelled grenade. One strong shot at armour, then a long reload; eight rounds, spent ones come back for mass; best from a window.",
                 "Піхотинець із реактивним гранатометом. Один сильний постріл по броні, потім довга перезарядка; вісім ракет, витрачені повертаються за масу; найкраще з вікна."),
         2, 100, (110, 800, 350), 4.4, icon=("bot", ["line"]),
         weapons=[weapon("RPG", "РПГ", ammo=8, rearm=30, rearm_mass=12, prefer="armored", damage=150, range=45, reload=9.0, speed=26, kind="direct", damage_type="AP", radius=1.5, spread=0.5, aim_time=1.5, turret=rifle_turret())])
infantry("marksman", ("Marksman", "Снайпер", "Patient shooter with a scoped rifle: picks off infantry from far away, and shrugs off the wait for a clear shot.",
                      "Терплячий стрілець з оптичною гвинтівкою: вибиває піхоту здалеку."),
         2, 70, (90, 900, 400), 4.4, icon=("bot", ["scope"]),
         weapons=[weapon("Scoped Rifle", "Снайперська гвинтівка", prefer="infantry", damage=48, range=115, reload=5.5, speed=150, kind="direct", damage_type="SmallArms", spread=0.2, aim_time=1.4, snipe=True, turret=rifle_turret())])
infantry("manpads", ("MANPADS Gunner", "Зенітник ПЗРК", "Infantry with a shoulder-fired anti-air missile. Six rounds; spent rounds come back for mass.",
                     "Піхотинець із переносним зенітним комплексом. Шість ракет; витрачені повертаються за масу."),
         2, 85, (100, 900, 380), 4.4, icon=("bot", ["arc", "chevron"]), cats=["anti_air"],
         weapons=[weapon("Homing AA Missile", "Зенітна ракета", ammo=6, rearm=60, rearm_mass=18, damage=105, range=78, reload=6.5, speed=38, kind="missile", damage_type="AP", turn_rate=140, aim_time=0.6, turret=rifle_turret(), targets=["air"])])
infantry("mortar_team", ("Mortar Crew", "Мінометний розрахунок", "Two men and a mortar: lobs shells over walls and hills at what the scouts see. Cannot fire up close; fires only when still.",
                         "Двоє людей і міномет: закидає міни за стіни й пагорби туди, що бачать розвідники. Не б'є зблизька; стріляє лише стоячи."),
         2, 90, (95, 700, 380), 3.8, icon=("bot", ["dot"]), size=(0.9, 0.9, 0.9), cats=["artillery"],
         weapons=[weapon("Mortar", "Міномет", damage=48, range=105, reload=3.8, speed=50, kind="high_arc", damage_type="Explosive", radius=4.0, min_range=25, spread=7.0, aim_time=0.5, hold=3.0, turret=rifle_turret())])
infantry("quad_pilot", ("Quadcopter Pilot", "Пілот квадрокоптера", "Hobbyist with a scout quadcopter that flies ahead and locks its camera on enemies. A lost quadcopter is replaced after 20 s. Eight in stock, one more every 20 s for mass. Armed only with a pistol.",
                        "Аматор зі розвідувальним квадрокоптером, що летить уперед і стежить камерою за ворогами. Втрачений квадрокоптер замінюється за 20 с. Вісім у запасі, ще один кожні 20 с за масу. Озброєний лише пістолетом."),
         3, 80, (170, 1800, 700), 4.2, icon=("bot", ["ring"]), drone={"unit": "quadcopter", "cooldown": 20, "leash": 75, "capacity": 8, "recharge": 20, "recharge_mass": 12}, assault=3,
         weapons=[weapon("Pistol", "Пістолет", prefer="infantry", damage=2, range=10, reload=0.5, speed=30, kind="direct", damage_type="SmallArms", spread=0.8, turret=rifle_turret())])
infantry("fpv_pilot", ("FPV Pilot", "FPV-пілот", "Wears goggles and flies a kamikaze FPV drone as strong as an anti-tank missile into the nearest target; a new drone is ready 20 s after the last. Eight drones in stock, one more every 20 s for mass. Armed only with a pistol.",
                       "В окулярах веде FPV-дрон-камікадзе з силою протитанкової ракети в найближчу ціль; новий дрон готовий за 20 с. Вісім дронів у запасі, ще один кожні 20 с за масу. Озброєний лише пістолетом."),
         3, 80, (200, 2100, 750), 4.2, icon=("bot", ["chevron"]), drone={"unit": "fpv_drone", "cooldown": 20, "leash": 75, "capacity": 8, "recharge": 20, "recharge_mass": 12}, assault=3,
         weapons=[weapon("Pistol", "Пістолет", prefer="infantry", damage=2, range=10, reload=0.5, speed=30, kind="direct", damage_type="SmallArms", spread=0.8, turret=rifle_turret())])

# ------------------------------------------------------------------------------------------------ drones
add("quadcopter", ("Scout Quadcopter", "Розвідувальний квадрокоптер", "A Quadcopter Pilot's drone. Flies ahead, its camera locks onto enemies, and it keeps clear of known anti-air. Falls when jammed.",
                   "Дрон пілота квадрокоптера. Летить уперед, камера захоплює ворогів, облітає відому ППО. Падає під глушінням."),
    cargo=0, wreck=False, categories=["drone"], stealth=1, tier=3, hp=45, armor="Air", cost={"mass": 25, "energy": 250, "time": 90}, size=[0.4, 0.15, 0.4], hit_box=[0.3, 0.2, 0.3],
    icon={"shape": "air", "glyphs": ["ring"]}, model=mdl("quadcopter", 1.0, spin=[{"bone": f"Rotor{i}", "axis": [0, 1, 0], "speed": s} for i, s in ((1, 2400), (2, -2400), (3, -2400), (4, 2400))]),
    move={"kind": "hover", "speed": 26.0, "accel": 36.0, "turn": 300, "altitude": 11}, vision=28, spot_time=6, spot_time_moving=1.5, binoculars={"range": 140, "angle": 20, "turn": 60, "scan": 180},
    spawned_noportrait=True)
add("fpv_drone", ("FPV Drone", "FPV-дрон", "A kamikaze quadcopter flown by an FPV Pilot. Dives into its target with a shaped charge. Falls when jammed.",
                  "Квадрокоптер-камікадзе FPV-пілота. Влітає в ціль із кумулятивним зарядом. Падає під глушінням."),
    cargo=0, wreck=False, categories=["drone"], stealth=1, tier=3, hp=30, armor="Air", cost={"mass": 25, "energy": 250, "time": 90}, size=[0.4, 0.15, 0.4], hit_box=[0.25, 0.2, 0.25],
    icon={"shape": "air", "glyphs": ["chevron"]}, model=mdl("fpv_drone", 1.0, spin=[{"bone": f"Rotor{i}", "axis": [0, 1, 0], "speed": s} for i, s in ((1, 2600), (2, -2600), (3, -2600), (4, 2600))]),
    move={"kind": "hover", "speed": 38.0, "accel": 50.0, "turn": 360, "altitude": 7}, vision=18, spot_time=6, spot_time_moving=1.5,
    weapons=[weapon("Improvised Charge", "Саморобний заряд", damage=290, range=6, reload=1.0, speed=25, kind="missile", damage_type="AP", radius=1.5, turn_rate=400, ammo=1, suicide=True, targets=["land"])],
    spawned_noportrait=True)

# ------------------------------------------------------------------------------------------------ cars
CAR = dict(armor="Light", built_by="land", select_sound="select_vehicle", spot_time=3, spot_time_moving=1.0)


def car(id, texts, tier, hp, cost, size, move, icon, weapons=(), vision=26, armor="Light", **extra):
    f = dict(CAR, tier=tier, hp=hp, cost={"mass": cost[0], "energy": cost[1], "time": cost[2]}, size=list(size), hit_box=list(size), icon={"shape": "land", "glyphs": icon},
             move=move, vision=vision, weapons=list(weapons))
    f["armor"] = armor
    f.update(extra)
    return add(id, texts, **f)


car("sedan", ("Sedan", "Легковик", "A battered family car. Very fast, carries four infantry (L load, K unload) under no armour at all. The leader starts with one.",
              "Побитий сімейний автомобіль. Дуже швидкий, возить четверо піхотинців (L завантажити, K вивантажити) без жодної броні. У лідера він є з самого початку."),
    1, 110, (35, 300, 160), (1.7, 1.35, 3.6), {"kind": "land", "speed": 9.0, "reverse": 4.5, "accel": 4.5, "turn": 120}, ["cargo"], categories=["transport"], transport={"capacity": 4}, cargo=0)
car("technical", ("Technical", "Технічка", "Pickup truck with a machine gun on the back. Fast and cheap: hunts infantry and scouts, dies to anything bigger.",
                  "Пікап із кулеметом у кузові. Швидкий і дешевий: полює на піхоту й розвідників, гине від усього більшого."),
    1, 95, (45, 380, 180), (1.8, 1.5, 3.7), {"kind": "land", "speed": 7.4, "reverse": 4.0, "accel": 3.8, "turn": 110}, ["ring"],
    weapons=[weapon("Pickup Machine Gun", "Кулемет на пікапі", prefer="infantry", damage=1.6, damage_type="SmallArms", range=22, reload=0.9, speed=75, kind="direct", salvo=4, salvo_delay=0.07, spread=0.8, turret=VEH_TURRET(180, 85))], vision=36)
car("minibus", ("Armored Minibus", "Броньована маршрутка", "A city minibus welded over with steel plates: carries ten infantry (L load, K unload). Stops rifles and machine guns, little more.",
                "Міська маршрутка, обварена сталевими листами: возить десятьох піхотинців (L завантажити, K вивантажити). Тримає кулі гвинтівок і кулеметів, не більше."),
    2, 170, (70, 700, 380), (2.0, 1.9, 4.6), {"kind": "land", "speed": 5.4, "reverse": 3.0, "accel": 2.8, "turn": 90}, ["cargo", "frame"], categories=["armored", "transport"], transport={"capacity": 10}, armor="LightTank", cargo=0)
car("atgm_jeep", ("Rocket Jeep", "Джип з ПТРК", "Old jeep with a guided anti-tank missile launcher bolted on. One strong guided shot, a long wait for the next.",
                  "Старий джип із кріпленням керованої протитанкової ракети. Один сильний керований постріл, довге очікування наступного."),
    2, 130, (190, 1500, 700), (1.7, 1.5, 3.3), {"kind": "land", "speed": 6.0, "reverse": 3.5, "accel": 2.8, "turn": 100}, ["line"], armor="LightTank", categories=["armored"],
    weapons=[weapon("Guided Missile Launcher", "Установка керованих ракет", prefer="armored", damage=650, range=85, reload=26.0, speed=24, kind="missile", damage_type="AP", turn_rate=70, aim_time=1.0, turret=VEH_TURRET(60, 20))])
car("flak_pickup", ("Flak Pickup", "Пікап із зенітками", "Pickup carrying a quad of old anti-aircraft machine guns. Shoots at aircraft, and at the ground like a machine gun.", "Пікап зі счетвіркою старих зенітних кулеметів. Б'є по літаках, а по землі - як кулемет."),
    2, 150, (140, 900, 420), (1.8, 1.7, 3.7), {"kind": "land", "speed": 5.8, "reverse": 3.0, "accel": 2.6, "turn": 90}, ["arc"], armor="LightTank", categories=["armored", "anti_air"],
    weapons=[weapon("Quad Machine Gun (Air)", "Счетверений кулемет (по повітрю)", damage=3, range=75, reload=0.7, speed=110, kind="direct", damage_type="Autocannon", salvo=5, salvo_delay=0.06, spread=0.8, turret=VEH_TURRET(120, 180), targets=["air", "land"])])
car("rocket_pickup", ("Rocket Pickup", "Пікап з ракетами", "Pickup with a rack of unguided rockets: a ripple of blasts over a wide patch, long range and little accuracy.",
                      "Пікап зі стійкою некерованих ракет: серія вибухів на широкій ділянці, далеко й неточно."),
    2, 120, (150, 1100, 520), (1.8, 1.7, 3.7), {"kind": "land", "speed": 5.6, "reverse": 3.0, "accel": 2.4, "turn": 75}, ["dot"], armor="LightTank", categories=["armored", "artillery"],
    weapons=[weapon("Rocket Rack", "Ракетна стійка", damage=18, range=125, reload=7.0, speed=48, kind="high_arc", damage_type="Explosive", radius=3.0, min_range=30, salvo=6, salvo_delay=0.25, spread=9.0, aim_time=0.6, hold=2.0, turret=VEH_TURRET(25, 50))])
car("tractor_cannon", ("Tractor Cannon", "Трактор-гармата", "Farm tractor armoured with welded plates and a field gun taken from a museum. The toughest vehicle the movement can make, still no match for a real tank.",
                       "Сільськогосподарський трактор, броньований зварними листами, з музейною польовою гарматою. Найміцніша машина руху, але не рівня справжньому танку."),
    2, 340, (210, 850, 600), (2.0, 1.8, 3.2), {"kind": "land", "speed": 3.2, "reverse": 1.8, "accel": 1.1, "turn": 55}, ["plus", "bar"], armor="MediumTank", categories=["armored"],
    weapons=[weapon("Field Gun", "Польова гармата", prefer="armored", damage=130, range=68, reload=3.6, speed=55, kind="direct", damage_type="AP", radius=1.25, spread=0.35, aim_time=0.8, turret=VEH_TURRET(30, 50)),
             weapon("Hull Machine Gun", "Корпусний кулемет", prefer="infantry", damage=1, damage_type="SmallArms", range=24, reload=1.2, speed=90, kind="direct", salvo=3, salvo_delay=0.08, spread=0.7, turret=VEH_TURRET(120, 90), targets=["land"])])
car("gun_truck", ("Gun Truck", "Гарматна вантажівка", "Support vehicle on a welded truck chassis, like the Coalition's Surf: twin heavy machine guns with explosive rounds that sweep infantry and soft cars at short range. Thin armour, weak against tanks.",
                  "Машина підтримки на зварному шасі вантажівки, подібна до «Прибою» Коаліції: здвоєні великокаліберні кулемети з вибуховими кулями косять піхоту й легку техніку зблизька. Тонка броня, слабка проти танків."),
    2, 300, (170, 1200, 520), (1.8, 1.6, 3.7), {"kind": "land", "speed": 5.2, "reverse": 3.0, "accel": 2.4, "turn": 80}, ["plus", "frame"], armor="LightTank", categories=["armored"],
    model=mdl("gun_truck", 1.0, "technical"), portrait="icons/units/technical.png",
    weapons=[weapon("Heavy Machine Guns", "Великокаліберні кулемети", prefer="infantry", damage=5, range=40, reload=1.4, speed=75, kind="direct", damage_type="Autocannon", radius=2.0, splash=0.6, salvo=6, salvo_delay=0.08, spread=0.9, turret=VEH_TURRET(120, 90), targets=["land"])])
car("rocket_truck", ("Rocket Truck", "Вантажівка-залпівник", "A flatbed truck with a battery of rocket tubes. Very long range, big blasts, painfully slow reload; needs scouts.",
                     "Вантажівка з батареєю ракетних труб. Дуже далеко, великі вибухи, болісно довге перезаряджання; потрібні розвідники."),
    3, 260, (520, 4200, 1500), (2.2, 2.1, 5.2), {"kind": "land", "speed": 3.8, "reverse": 2.6, "accel": 1.4, "turn": 55}, ["dot", "bar"], armor="LightTank", categories=["armored", "artillery"], vision=22,
    weapons=[weapon("Rocket Battery", "Ракетна батарея", damage=45, range=210, reload=20.0, speed=70, kind="high_arc", damage_type="Explosive", radius=5.5, min_range=50, salvo=8, salvo_delay=0.3, spread=10.0, aim_time=1.5, hold=5.0, turret=VEH_TURRET(14, 35))])

car("bomb_truck", ("Bomb Truck", "Вантажівка-бомба", "A remote-controlled delivery van packed with explosives and driven by wire from afar. Give it a ground target (an Attack order): it races there and blows itself up with a huge blast. Fast, fragile, one use; a long way from Coalition's missiles, but just as final.",
                   "Дистанційно кероване фургонне авто, набите вибухівкою, яким рулять здалеку. Дайте йому наземну ціль (наказ атаки): воно мчить туди й підриває себе величезним вибухом. Швидке, крихке, одноразове; далеко не ракета Коаліції, але так само остаточне."),
    2, 110, (130, 900, 330), (1.8, 1.7, 4.0), {"kind": "land", "speed": 10.5, "reverse": 3.0, "accel": 5.0, "turn": 110}, ["chevron", "bar"], armor="Light", categories=["missile"], wreck=False, vision=22,
    weapons=[weapon("Truck Bomb", "Автомобільна бомба", damage=1500, range=5, reload=1.0, speed=30, kind="missile", damage_type="Explosive", radius=14, turn_rate=400, ammo=1, suicide=True, turret=VEH_TURRET(720, 360), targets=["land"])])

# ------------------------------------------------------------------------------------------------ air
AIR = dict(armor="Air", built_by="air", spot_time=4, spot_time_moving=1.0)


def aircraft(id, texts, tier, hp, cost, size, move, icon, weapons=(), vision=30, **extra):
    f = dict(AIR, tier=tier, hp=hp, cost={"mass": cost[0], "energy": cost[1], "time": cost[2]}, size=list(size), hit_box=list(extra.pop("hit_box", size)), icon={"shape": "air", "glyphs": icon},
             move=move, vision=vision, weapons=list(weapons))
    f.update(extra)
    return add(id, texts, **f)


aircraft("deltaplane", ("Hang Glider", "Дельтаплан", "A motorised hang glider. Silent, slow, sees far; unarmed.", "Моторний дельтаплан. Тихий, повільний, далеко бачить; без зброї."),
         1, 70, (70, 900, 420), (1.4, 0.4, 1.6), {"kind": "plane", "speed": 8.5, "turn": 50, "altitude": 12}, ["ring"], vision=75, hit_box=[1.4, 0.9, 1.4], binoculars={"range": 200, "angle": 24, "turn": 50, "scan": 90},
         model=mdl("deltaplane", 1.0, spin=[{"bone": "Prop", "axis": [0, 0, 1], "speed": 1500}]))
aircraft("ultralight", ("Ultralight", "Мотодельтаплан", "A light plane with a machine gun on the strut: strafes infantry and cars, falls to any anti-air.",
                        "Легкий літак із кулеметом на стійці: обстрілює піхоту й машини, падає від будь-якої ППО."),
         2, 130, (140, 1500, 600), (2.2, 0.8, 1.8), {"kind": "plane", "speed": 12.0, "turn": 60, "altitude": 11}, ["plus"], hit_box=[2.2, 1.0, 1.8],
         weapons=[weapon("Strut Machine Gun", "Кулемет на стійці", prefer="infantry", damage=2.5, damage_type="SmallArms", range=26, reload=0.4, speed=100, kind="direct", spread=0.7, targets=["land"], muzzle_bone="Muzzle")],
         model=mdl("ultralight", 1.0, spin=[{"bone": "Prop", "axis": [0, 0, 1], "speed": 1700}]))
aircraft("crop_duster", ("Crop Duster", "Кукурузник", "Farm biplane with a rack of homemade bombs: slow, fragile, and heavier on the ground than it looks.",
                         "Сільськогосподарський біплан зі стійкою саморобних бомб: повільний, крихкий, але на землі б'є сильніше, ніж здається."),
         2, 260, (230, 1700, 650), (2.6, 0.7, 2.4), {"kind": "plane", "speed": 9.5, "turn": 40, "altitude": 12}, ["dot"], hit_box=[2.8, 1.0, 2.3],
         weapons=[weapon("Homemade Bombs", "Саморобні бомби", damage=45, range=40, reload=9.0, speed=0, kind="bomb", damage_type="Explosive", radius=3.4, salvo=5, salvo_delay=0.16, targets=["land"])],
         model=mdl("crop_duster", 1.0, spin=[{"bone": "Prop", "axis": [0, 0, 1], "speed": 1400}]))
aircraft("heli", ("Old Helicopter", "Старий гелікоптер", "A patched-up transport helicopter that somebody kept running. Carries eight land units (L load, K unload).",
                  "Залатаний транспортний гелікоптер, який хтось зберіг на ходу. Бере вісім наземних одиниць (L завантажити, K вивантажити)."),
         3, 560, (270, 3600, 1400), (3.8, 2.0, 7.0), {"kind": "hover", "speed": 9.0, "reverse": 3.0, "accel": 4.0, "turn": 100, "altitude": 8}, ["cargo", "bar"], vision=26, categories=["transport"],
         transport={"capacity": 8}, cargo=0, hit_box=[3.4, 2.1, 6.8], model=mdl("heli", 1.0, spin=[{"bone": "Rotor", "axis": [0, 1, 0], "speed": 900}, {"bone": "TailRotor", "axis": [1, 0, 0], "speed": 1400}]))

# ------------------------------------------------------------------------------------------------ boats
NAV = dict(armor="Light", built_by="naval", select_sound="select_vehicle", spot_time=3, spot_time_moving=1.0, cargo=0)
add("canoe", ("Canoe", "Каное", "Paddled canoe: carries three infantry (L load, K unload) over deep water. Unarmed, quiet and cheap.",
              "Весляне каное: возить трьох піхотинців (L завантажити, K вивантажити) глибокою водою. Без зброї, тихе й дешеве."),
    tier=1, hp=90, cost={"mass": 25, "energy": 150, "time": 120}, size=[0.9, 0.5, 3.0], hit_box=[0.9, 0.6, 3.0], icon={"shape": "ship", "glyphs": ["cargo"]}, categories=["naval", "transport"], transport={"capacity": 3},
    move={"kind": "land", "naval": True, "speed": 4.2, "reverse": 2.0, "accel": 1.8, "turn": 60}, vision=30, **NAV)
add("fishing_boat", ("Fishing Boat", "Рибальський човен", "Fishing boat with a machine gun and an RPG on the deck. Slower than a patrol boat, hits harder against armour.",
                     "Рибальський човен із кулеметом і РПГ на палубі. Повільніший за патрульний катер, сильніше б'є броню."),
    tier=2, hp=520, cost={"mass": 300, "energy": 2600, "time": 1100}, size=[1.8, 1.4, 5.0], hit_box=[1.8, 1.5, 5.0], icon={"shape": "ship", "glyphs": ["plus", "line"]}, categories=["armored", "naval"],
    move={"kind": "land", "naval": True, "speed": 4.6, "reverse": 1.8, "accel": 1.4, "turn": 40}, vision=40,
    weapons=[weapon("Deck Machine Gun", "Палубний кулемет", prefer="infantry", damage=3, damage_type="SmallArms", range=50, reload=0.5, speed=90, kind="direct", salvo=4, salvo_delay=0.05, spread=0.7, turret=VEH_TURRET(120, 120), targets=["land", "air"]),
             weapon("Deck RPG", "Палубний РПГ", prefer="armored", damage=190, damage_type="AP", range=55, reload=8.0, speed=30, kind="direct", radius=1.5, spread=0.5, aim_time=1.0, turret={"yaw_speed": 100, "pitch_speed": 100, "yaw_bone": "Turret2", "pitch_bone": "Turret2_Barrel", "muzzle_bone": "Turret2_Muzzle"}, targets=["land"])],
    **{k: v for k, v in NAV.items() if k != "armor"}, armor="LightTank")

# ------------------------------------------------------------------------------------------------ buildings built from the ground
def structure(id, texts, tier, hp, cost, fp, icon, built_by="structure", armor="Structure", vision=0, **extra):
    side = fp * 2.0
    f = dict(tier=tier, hp=hp, armor=armor, cost={"mass": cost[0], "energy": cost[1], "time": cost[2]}, size=[side, extra.pop("height", 2.5), side], footprint=fp, icon={"shape": icon[0], "glyphs": icon[1]},
             built_by=built_by, vision=vision)
    f["hit_box"] = extra.pop("hit_box", list(f["size"]))
    f.update(extra)
    return add(id, texts, **f)


SHELL = "Anyone can live in it, infantry garrison it and fire from the windows, and an organizer can fit it out as a workshop, generator or the like. Takes ages to put up: finding a house to convert is far cheaper."
SHELL_UK = "У ній може жити будь-хто, піхота займає її й стріляє з вікон, а організатор може облаштувати її під майстерню, генератор тощо. Зводиться вічність: знайти будинок для переобладнання набагато дешевше."
structure("shack", ("Shack", "Халупа", "One-room shack of boards and sheet metal. " + SHELL, "Однокімнатна халупа з дошок і бляхи. " + SHELL_UK), 1, 350, (90, 700, 500), 1, ("structure", ["cargo"]), transport={"capacity": 2}, height=2.0)
structure("tenement", ("Tenement", "Барак", "Crooked two-storey shanty of salvaged panels. " + SHELL, "Кривий двоповерховий барак із підібраних панелей. " + SHELL_UK), 1, 700, (200, 1500, 900), 2, ("structure", ["cargo", "frame"]), transport={"capacity": 3}, height=3.2)
structure("slum_block", ("Slum Block", "Нетрі", "Block of stacked shacks. Garrisons six, and can be fitted out as a tier 2 factory. " + SHELL, "Квартал нагромаджених халуп. Вміщує шестеро, можна облаштувати під фабрику 2 рівня. " + SHELL_UK), 2, 1400, (520, 3600, 1800), 4, ("structure", ["cargo"]), transport={"capacity": 6}, height=5.0)
structure("shanty_hall", ("Shanty Hall", "Велика халупа", "A huge hall of corrugated sheets and scaffold. Garrisons eight, and can be fitted out as a tier 3 factory. " + SHELL, "Величезна зала з гофролиста й риштувань. Вміщує вісьмох, можна облаштувати під фабрику 3 рівня. " + SHELL_UK), 3, 2200, (1000, 7000, 3200), 6, ("structure", ["cargo"]), transport={"capacity": 8}, height=6.0)
structure("hand_pump", ("Hand Pump", "Ручна помпа", "Squeezes mass out of a deposit with muscle and scrap. Weak and flimsy, but cheap and quick to put up.", "Видобуває масу з родовища за допомогою м'язів і брухту. Слабка й тендітна, зате дешева й швидко зводиться."),
          1, 300, (35, 300, 150), 1, ("structure", ["mass", "dot"]), eco={"mass": 1.6, "upkeep": 3}, needs_deposit=True, height=1.6,
          upgrade="motor_pump", build={"rate": 8, "range": 0, "categories": [], "tier": 1})
structure("motor_pump", ("Motor Pump", "Моторна помпа", "A hand pump with a moped engine bolted on: more mass from the same deposit. Upgraded from a hand pump in place, or built straight on a deposit.", "Ручна помпа з прикрученим двигуном від мопеда: більше маси з того самого родовища. Поліпшується з ручної помпи на місці або будується просто на родовищі."),
          2, 700, (140, 1000, 300), 1, ("structure", ["mass", "dot"]), eco={"mass": 2.6, "upkeep": 8}, needs_deposit=True, height=1.8,
          upgrade="diesel_pump", build={"rate": 12, "range": 0, "categories": [], "tier": 2})
structure("diesel_pump", ("Diesel Pump", "Дизельна помпа", "A tractor diesel driving a proper well pump, under a tin roof: the most a deposit gives the movement. Upgraded from a motor pump in place, or built straight on a deposit.", "Тракторний дизель, що крутить справжній свердловинний насос під бляшаним дахом: найбільше, що родовище дає руху. Поліпшується з моторної помпи на місці або будується просто на родовищі."),
          3, 1400, (380, 3200, 600), 1, ("structure", ["mass", "dot"]), eco={"mass": 4.2, "upkeep": 18}, needs_deposit=True, height=2.4)
structure("scrap_generator", ("Scrap Generator", "Генератор з брухту", "A car engine on blocks burning whatever there is: a little energy anywhere, no building needed. It stands in the open, so the enemy sees it like any building.",
                              "Автомобільний двигун на цеглинах, що спалює все підряд: трохи енергії будь-де, будівля не потрібна. Стоїть просто неба, тож ворог бачить його як будь-яку споруду."),
          1, 250, (30, 240, 120), 1, ("structure", ["bolt", "dot"]), eco={"energy": 7, "store_energy": 100}, height=1.9)
structure("boat_dock", ("Boat Dock", "Причал", "A few planks and tyres on the shore. Builds canoes and fishing boats; goes on a shoreline.", "Кілька дощок і шин на березі. Будує каное й рибальські човни; ставиться на березі."),
          2, 700, (160, 1100, 700), 2, ("factory", ["ship"]), shore=True, vision=20, build={"rate": 8, "range": 0, "categories": ["naval"], "tier": 2}, eco={"store_mass": 40}, height=2.0)
MON = "Cheap and quiet: it has to be seen for a long time before the enemy notices it. Gives real sight, not radar, over a smaller circle than a radar; sight is blocked by trees and buildings like any other. Needs a little energy."
MON_UK = "Дешева й тиха: ворог помічає її лише після довгого споглядання. Дає справжній огляд, а не радар, на меншому колі, ніж радар; огляд блокують дерева й будівлі. Потребує трохи енергії."
structure("monitor_pole", ("Perimeter Monitoring Pole", "Периметральна станція спостереження", "A pole with a bunch of webcams. " + MON, "Стовп із пучком вебкамер. " + MON_UK), 1, 120, (30, 300, 250), 1, ("structure", ["ring"]),
          stealth=3, spot_time=14, spot_time_moving=14, vision=60, eco={"upkeep": 3}, upgrade="monitor_mast", build={"rate": 8, "range": 0, "categories": [], "tier": 1}, height=5.0, hit_box=[0.6, 5.0, 0.6])
structure("monitor_mast", ("Perimeter Monitoring Mast", "Периметральна щогла спостереження", "A taller mast with more cameras and a solar panel. " + MON, "Вища щогла з більшою кількістю камер і сонячною панеллю. " + MON_UK), 2, 220, (60, 600, 400), 1, ("structure", ["ring", "wave"]),
          stealth=3, spot_time=14, spot_time_moving=14, vision=88, eco={"upkeep": 5}, upgrade="monitor_array", height=6.5, hit_box=[0.9, 6.5, 0.9])
structure("monitor_array", ("Perimeter Monitoring Array", "Периметральний комплекс спостереження", "A mast with a ring of cameras, a dish and a car battery. " + MON, "Щогла з кільцем камер, тарілкою й автомобільним акумулятором. " + MON_UK), 3, 320, (110, 1100, 650), 1, ("structure", ["ring", "bar"]),
          stealth=3, spot_time=14, spot_time_moving=14, vision=120, eco={"upkeep": 8}, height=8.0, hit_box=[1.2, 8.0, 1.2])

# fortifications: better than the Coalition's
structure("barricade", ("Barricade", "Барикада", "A wall of tyres, crates and rubble; draw a line with the right mouse button. Shots through it lose 60 % of their damage to it. Infantry of every side take cover behind it. Units can cross it.",
                        "Стіна з шин, ящиків і уламків; проведіть лінію правою кнопкою миші. Постріли крізь неї втрачають 60 % шкоди. Піхота всіх сторін ховається за нею. Техніка може її перетнути."),
          1, 1600, (6, 30, 35), 1, ("structure", ["bar"]), built_by="fortification", fieldwork={"cover": 0.6}, wreck=False, height=1.0)
structure("foxhole", ("Foxhole", "Окопчик", "A piece of dug trench; draw a line with the right mouse button. The ground stays dug when it is destroyed. Infantry in it take only part of every hit.",
                      "Шматок викопаного окопу; проведіть лінію правою кнопкою миші. Земля лишається копаною після знищення. Піхота в ньому приймає лише частину кожного влучання."),
          1, 500, (4, 70, 45), 1, ("structure", ["frame"]), built_by="fortification", fieldwork={"cover": 0.7, "dig": 0.9}, wreck=False, height=1.1,
          model=mdl("foxhole", 1.0, "trench"))
structure("sniper_roost", ("Sniper Roost", "Снайперське гніздо", "A lookout on stilts for two infantry: from its platform they see and use their binoculars 1.8 times as far and fire from up there.",
                           "Спостережний пост на палях для двох піхотинців: з платформи вони бачать і користуються біноклем у 1,8 раза далі й стріляють звідти."),
          2, 600, (70, 500, 260), 1, ("structure", ["cargo", "ring"]), built_by="fortification", transport={"capacity": 2, "vision": 1.8}, vision=30, height=6.0)
structure("mg_nest", ("Machine Gun Nest", "Кулеметне гніздо", "Sandbagged machine gun on a pallet. Shreds infantry and cars, bounces off armour. Cheap and quick.",
                      "Кулемет у мішках з піском на піддоні. Косить піхоту й машини, відскакує від броні. Дешеве й швидке."),
          1, 900, (90, 700, 200), 1, ("structure", ["plus"]), vision=26, height=1.4,
          weapons=[weapon("Nest Machine Gun", "Кулемет гнізда", prefer="infantry", damage=3, damage_type="SmallArms", range=60, reload=0.4, speed=75, kind="direct", salvo=3, salvo_delay=0.05, spread=0.5, turret={"yaw_speed": 100, "pitch_speed": 60, "yaw_bone": "Turret", "pitch_bone": "Turret_Barrel", "muzzle_bone": "Turret_Muzzle"})])
structure("aa_nest", ("Flak Nest", "Зенітне гніздо", "Four old machine guns pointing at the sky. They also rake the ground like a machine gun nest.", "Чотири старі кулемети, спрямовані в небо. Косять і по землі, як кулеметне гніздо."),
          1, 800, (120, 900, 220), 1, ("structure", ["arc"]), vision=26, height=1.6,
          weapons=[weapon("Flak Machine Guns", "Зенітні кулемети", damage=3.5, range=80, reload=0.6, speed=110, kind="direct", damage_type="Autocannon", salvo=5, salvo_delay=0.06, spread=0.7, targets=["air", "land"], turret={"yaw_speed": 150, "pitch_speed": 150, "yaw_bone": "Turret", "pitch_bone": "Turret_Barrel", "muzzle_bone": "Turret_Muzzle"})])
structure("rpg_nest", ("RPG Nest", "Гніздо РПГ", "A firing slit with a stack of rocket grenades. Strong against armour at middle range.", "Бійниця зі стосом реактивних гранат. Сильне проти броні на середній відстані."),
          2, 900, (140, 1100, 300), 1, ("structure", ["line"]), vision=26, height=1.6,
          weapons=[weapon("Heavy RPG", "Важкий РПГ", prefer="armored", damage=260, range=72, reload=6.5, speed=30, kind="direct", damage_type="AP", radius=1.5, spread=0.4, aim_time=0.8, turret={"yaw_speed": 70, "pitch_speed": 60, "yaw_bone": "Turret", "pitch_bone": "Turret_Barrel", "muzzle_bone": "Turret_Muzzle"})])
structure("mortar_pit", ("Mortar Pit", "Мінометна яма", "Dug-in mortar behind a ring of sandbags. Cannot fire up close.", "Вкопаний міномет за кільцем мішків із піском. Не б'є зблизька."),
          2, 1000, (160, 1200, 350), 2, ("structure", ["dot"]), vision=26, height=1.2, categories=["artillery"],
          weapons=[weapon("Pit Mortar", "Міномет ями", damage=55, range=118, reload=3.0, speed=50, kind="high_arc", damage_type="Explosive", radius=4.5, min_range=25, spread=4.0, aim_time=0.5, turret={"yaw_speed": 20, "pitch_speed": 50, "yaw_bone": "Turret", "pitch_bone": "Turret_Barrel", "muzzle_bone": "Turret_Muzzle"})])
add("ap_ied", ("Anti-Personnel IED", "Протипіхотний СВП", "Improvised mine, laid only in circles: click for a small field, drag for a bigger one, mouse wheel for the density. Never on radar and hard to spot; infantry stepping on it lose about half their hit points. Vehicles drive over it.",
               "Саморобна міна, ставиться лише колами: клацніть для малого поля, протягніть для більшого, коліщатко - густина. Не видно на радарі, важко помітити; піхотинці, що наступили, втрачають половину здоров'я. Техніка проїжджає."),
    tier=1, hp=40, armor="Structure", cost={"mass": 3, "energy": 25, "time": 20}, size=[0.48, 0.16, 0.48], hit_box=[0.48, 0.16, 0.48], footprint=1, stealth=3, spot_time=15, spot_time_moving=15,
    mine={"damage": 36, "damage_type": "Explosive", "targets": "infantry", "trigger": 0.5, "radius": 4, "splash": 0.6, "clear": 1, "sight": 4, "defuse": 3}, wreck=False, icon={"shape": "structure", "glyphs": ["mine", "line"]},
    built_by="structure", vision=0, model=mdl("ap_ied", 1.0, "ap_mine"), portrait="icons/units/ap_mine.png")
add("at_ied", ("Anti-Vehicle IED", "Протитранспортний СВП", "A shell buried in the road, laid only in circles. Never on radar and hard to spot; a vehicle driving over it is crippled.",
               "Снаряд, закопаний у дорозі, ставиться лише колами. Не видно на радарі, важко помітити; машина, що наїхала, виходить з ладу."),
    tier=2, hp=80, armor="Structure", cost={"mass": 12, "energy": 90, "time": 50}, size=[0.9, 0.2, 0.9], hit_box=[0.9, 0.2, 0.9], footprint=1, stealth=3, spot_time=15, spot_time_moving=15,
    mine={"damage": 340, "damage_type": "Explosive", "targets": "vehicles", "trigger": 0.8, "radius": 2.5, "splash": 0.3, "clear": 1, "sight": 4, "defuse": 4}, wreck=False, icon={"shape": "structure", "glyphs": ["mine", "frame"]},
    built_by="fortification", vision=0, model=mdl("at_ied", 1.0, "at_mine"), portrait="icons/units/at_mine.png")

# ------------------------------------------------------------------------------------------------ conversions
CAP = {1: 2, 2: 3, 4: 6, 6: 8}
SIZE_UK = {1: "малу", 2: "середню", 4: "велику", 6: "найбільшу"}


def conv(group, id_base, texts, variants, icon, **common):
    """variants: {footprint: (tier, hp, (mass, energy, time), extra)}; the first one is what a builder's menu lists."""
    for fp, (tier, hp, cost, extra) in variants.items():
        f = dict(tier=tier, hp=hp, armor="Structure", cost={"mass": cost[0], "energy": cost[1], "time": cost[2]}, size=[fp * 2.0, 3.0, fp * 2.0], footprint=fp, convert={"group": group}, covert=True,
                 transport={"capacity": CAP[fp]}, built_by="convert", vision=extra.pop("vision", 18), icon={"shape": icon[0], "glyphs": icon[1] + extra.pop("glyphs", [])}, wreck=True)
        f.update(common)
        f.update(extra)
        if "portrait" not in f:
            f["portrait"] = f"icons/units/{id_base}.png"
        id = f"{id_base}{fp}"
        model = mdl(id_base, 1.0, "tenement")  # never drawn by itself: a fitted building keeps the model of what it was
        f["model"] = model
        u = {"id": id, "name": texts[0], "desc": texts[2]}
        TEXT[id] = texts
        u.update(f)
        UNITS.append(u)


FIT = " Fitted into a neutral or own building: it keeps looking like the building (to everyone else it is just another occupied neutral building) and is never shot at by itself. Size of the building decides the version. Infantry can garrison it like any building, but engineers never walk in by accident: a right-click on it means assist."
FIT_UK = " Облаштовується в нейтральній чи власній будівлі: зовні лишається тією самою будівлею (для всіх інших це звичайна зайнята нейтральна будівля), сама по собі не обстрілюється. Розмір будівлі визначає версію. Піхота може займати її як будь-яку будівлю, але інженери ніколи не заходять самі по собі: правий клік по ній означає допомогу."
conv("workshop", "workshop", ("Workshop", "Майстерня", "Builds land units: militia, cars, and with a bigger building (tier 2, 3) heavier things." + FIT, "Будує наземні одиниці: ополченців, машини, а у більшій будівлі (2, 3 рівень) - важчі." + FIT_UK),
     {2: (1, 600, (25, 200, 150), {}), 4: (2, 1500, (70, 600, 300), {}), 6: (3, 2600, (140, 1200, 500), {})}, ("factory", ["land"]), eco={"store_mass": 60, "store_energy": 500}, **{})
for u in UNITS[-3:]:
    u["build"] = {"rate": {2: 10, 4: 20, 6: 30}[u["footprint"]], "range": 0, "categories": ["land"], "tier": u["tier"]}
conv("hangar", "hangar", ("Hangar", "Ангар", "Builds aircraft: hang gliders, ultralights, crop dusters and with a big building helicopters." + FIT, "Будує літальні апарати: дельтаплани, мотодельтаплани, кукурузники, а у великій будівлі - гелікоптери." + FIT_UK),
     {2: (1, 600, (35, 300, 200), {}), 4: (2, 1500, (90, 800, 380), {}), 6: (3, 2600, (180, 1500, 600), {})}, ("factory", ["tri"]), eco={"store_mass": 60})
for u in UNITS[-3:]:
    u["build"] = {"rate": {2: 8, 4: 16, 6: 24}[u["footprint"]], "range": 0, "categories": ["air"], "tier": u["tier"]}
def factory_ups(id_base, ups, mark4="dot"):
    """In-place upgrades of a fitted-out factory (like Coalition's): the same building and footprint, a higher tier
    with a bigger build list and faster work. ups: {footprint: [(tier, hp, (mass, energy, time), build rate), ...]}."""
    for fp, steps in ups.items():
        base = next(u for u in UNITS if u["id"] == f"{id_base}{fp}")
        prev = base
        for tier, hp, cost, rate in steps:
            u = json.loads(json.dumps(base))
            u.pop("upgrade", None)  # the base already points at its first step: the last step upgrades to nothing
            u["id"] = f"{id_base}{fp}_t{tier}"
            u["tier"], u["hp"] = tier, hp
            u["cost"] = {"mass": cost[0], "energy": cost[1], "time": cost[2]}
            if isinstance(rate, dict):  # not a factory: its eco changes (recyclers)
                u["eco"] = rate
                u["build"] = {"rate": 10, "range": 0, "categories": [], "tier": tier}
                prev.setdefault("build", {"rate": 10, "range": 0, "categories": [], "tier": prev["tier"]})
            else:
                u["build"]["tier"], u["build"]["rate"] = tier, rate
            u["icon"]["glyphs"] = u["icon"]["glyphs"] + ["ring" if fp == 2 else mark4]  # told apart from the bigger building of the same tier
            u["name"] = f'{base["name"]} {tier}'
            TEXT[u["id"]] = (f'{TEXT[base["id"]][0]} {tier}', f'{TEXT[base["id"]][1]} {tier}', TEXT[base["id"]][2], TEXT[base["id"]][3])
            prev["upgrade"] = u["id"]
            UNITS.append(u)
            prev = u


factory_ups("workshop", {2: [(2, 900, (90, 700, 300), 20), (3, 1300, (200, 1600, 600), 30)], 4: [(3, 2200, (110, 900, 350), 30)]})
factory_ups("hangar", {2: [(2, 900, (100, 900, 320), 16), (3, 1300, (220, 1800, 600), 24)], 4: [(3, 2200, (120, 1000, 380), 24)]})

conv("generator", "generator", ("Generator", "Генератор", "Salvaged engines and car batteries: produces energy." + FIT, "Підібрані двигуни й автомобільні акумулятори: виробляє енергію." + FIT_UK),
     {1: (1, 300, (8, 60, 50), {"eco": {"energy": 8, "store_energy": 200}, "glyphs": ["bar"]}), 2: (1, 600, (20, 160, 100), {"eco": {"energy": 22, "store_energy": 400}}), 4: (2, 1500, (60, 500, 220), {"eco": {"energy": 65, "store_energy": 800}}), 6: (3, 2600, (120, 1000, 380), {"eco": {"energy": 140, "store_energy": 1200}})},
     ("structure", ["bolt"]))
conv("recycler", "recycler", ("Scrap Recycler", "Переробка брухту", "Melts scrap and sorts the leftovers of the old world: produces mass out of nothing but a little energy." + FIT, "Переплавляє брухт і сортує залишки старого світу: виробляє масу з майже нічого, потребує трохи енергії." + FIT_UK),
     {1: (1, 300, (10, 80, 60), {"eco": {"mass": 0.6, "upkeep": 2}, "glyphs": ["bar"]}), 2: (1, 600, (25, 200, 120), {"eco": {"mass": 1.3, "upkeep": 4}}), 4: (2, 1500, (70, 600, 250), {"eco": {"mass": 3.5, "upkeep": 10}}), 6: (3, 2600, (140, 1100, 420), {"eco": {"mass": 6.5, "upkeep": 18}})},
     ("structure", ["mass"]))
factory_ups("recycler", {2: [(2, 900, (80, 600, 250), {"mass": 3.0, "upkeep": 9}), (3, 1300, (180, 1400, 500), {"mass": 6.0, "upkeep": 18})], 4: [(3, 2200, (140, 1100, 400), {"mass": 7.5, "upkeep": 20})]}, mark4="frame")
for u in UNITS:
    if u["id"] in ("recycler2_t3", "recycler4_t3"):
        u.pop("build", None)  # last step: nothing more to upgrade to
conv("aid_station", "aid_station", ("Aid Station", "Пункт допомоги", "Volunteers who help with everything: automatically assists every construction, upgrade and repair within its radius." + FIT, "Волонтери, що допомагають в усьому: автоматично допомагають кожному будівництву, апгрейду й ремонту в радіусі." + FIT_UK),
     {2: (2, 900, (60, 400, 200), {"build": {"rate": 8, "range": 14, "categories": [], "tier": 2, "station": True}}), 4: (3, 1800, (150, 1000, 400), {"build": {"rate": 14, "range": 18, "categories": [], "tier": 3, "station": True}})},
     ("structure", ["eng"]))


# Hit boxes measured from the models (art/build.py prints them): width, height, length. Structures are capped at their footprint.
HB = {
    "sedan": (1.86, 1.36, 3.65), "technical": (1.96, 1.65, 3.73), "minibus": (2.12, 2.25, 4.9), "atgm_jeep": (1.88, 1.49, 3.3), "flak_pickup": (1.96, 1.69, 3.73),
    "rocket_pickup": (1.96, 1.5, 3.73), "tractor_cannon": (2.32, 2.58, 3.3), "rocket_truck": (2.36, 1.85, 5.29), "deltaplane": (2.62, 0.81, 1.82), "ultralight": (2.2, 0.99, 2.0),
    "crop_duster": (2.7, 1.15, 2.8), "heli": (1.9, 2.2, 7.8), "quadcopter": (0.9, 0.36, 0.9), "fpv_drone": (0.82, 0.44, 0.82), "canoe": (1.98, 0.57, 3.0), "fishing_boat": (1.9, 2.4, 5.0),
    "shack": (2.0, 2.2, 2.0), "tenement": (3.67, 4.5, 4.0), "slum_block": (7.9, 4.9, 7.7), "shanty_hall": (12.0, 5.6, 12.0), "hand_pump": (1.6, 1.77, 2.0), "motor_pump": (1.7, 1.8, 1.7), "diesel_pump": (1.95, 2.2, 1.93), "scrap_generator": (1.6, 1.92, 1.8), "boat_dock": (3.76, 2.2, 3.8),
    "monitor_pole": (0.74, 5.15, 0.7), "monitor_mast": (1.25, 6.14, 1.1), "monitor_array": (1.66, 7.59, 1.66), "mg_nest": (1.99, 0.9, 1.99), "aa_nest": (1.99, 0.6, 1.99),
    "rpg_nest": (2.0, 1.0, 2.0), "mortar_pit": (3.7, 0.7, 3.8), "sniper_roost": (2.0, 5.33, 2.0), "barricade": (1.96, 1.1, 1.2),
}

# ----------------------------------------------------------------------------------------------------- output
FACTION = {"id": "insurgence", "name": "Insurgence", "playable": True, "experimental": True, "last_stand": True, "reclaim_bonus": 0.5, "commander": "leader", "start_units": ["sedan"],
           "_comment": "Experimental faction: a human resistance fighting the machine-reliant Coalition. Instead of a base it fits out buildings of the map (convert: workshops, generators, hangars...) that stay looking like neutral buildings; slums it builds itself are expensive. Losing the leader does not end the side. Generated by tools/gen_insurgence.py.",
           "units": UNITS}


def write_json(path, obj, indent):
    with open(os.path.join(ROOT, path), "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(obj, indent=indent, ensure_ascii=False) + "\n")


def merge_lang(code, idx):
    path = os.path.join(ROOT, "assets", "lang", f"{code}.json")
    d = json.load(open(path, encoding="utf-8"))
    for id in REMOVED:
        d["units"].pop(id, None)
    for key in ("light_machine_gun",):  # weapons of the removed units that nobody else uses
        d["weapons"].pop(key, None)
    for id, t in TEXT.items():
        d["units"][id] = {"name": t[idx], "desc": t[idx + 2]}
    for name, uk in WEAPON_UK.items():
        key = slug(name)
        if code == "en":
            d["weapons"].setdefault(key, name)
        else:
            d["weapons"].setdefault(key, uk)
    d["hud_orders"]["hint_convert"] = "FIT OUT {}: click a neutral or own building (a house, a slum) of the right size. Shift keeps going." if code == "en" else "ОБЛАШТУВАТИ {}: клацніть нейтральну чи власну будівлю (будинок, халупу) потрібного розміру. Shift - продовжити."
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(d, indent=2, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    for u in UNITS:
        if u["id"] in HB:
            w, h, l = HB[u["id"]]
            if u.get("footprint"):
                side = u["footprint"] * 2.0
                w, l = min(w, side), min(l, side)
            u["hit_box"] = [w, h, l]
            u["size"] = [max(w, u["size"][0] if not u.get("footprint") else w), h, max(l, u["size"][2] if not u.get("footprint") else l)] if not u.get("footprint") else [u["footprint"] * 2.0, h, u["footprint"] * 2.0]
    seen = {}
    for u in UNITS:
        key = (u["icon"]["shape"], tuple(u["icon"]["glyphs"]), u["tier"])
        assert key not in seen, f"icon of {u['id']} equals {seen[key]}'s"
        seen[key] = u["id"]
    ids = [u["id"] for u in UNITS]
    assert len(ids) == len(set(ids)), "duplicate ids"
    write_json("assets/data/factions/insurgence.json", FACTION, 1)
    merge_lang("en", 0)
    merge_lang("uk", 1)
    print(len(UNITS), "units;", len(WEAPON_UK), "weapons")
