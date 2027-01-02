"""`riding player data`: a player's `Pos` right after `/ride`, and the `RootVehicle` of their data while they ride."""

import itertools

GROUP = 'riding player data'


def cases(cmd, setup):
    """`ServerPlayer.startRiding` seats the player at once (`positionRider`), before the vehicle's next tick.
    `ServerPlayer.saveParentVehicle` writes the root vehicle with its passengers, and the UUID of the one ridden."""
    vehicle, mob = '@e[tag=rp_v,limit=1]', '@e[tag=rp_m,limit=1]'
    pos = cmd('/data get entity @s Pos')
    root = [cmd(f'/data get entity @s RootVehicle.{key}') for key in ('Attach', 'Entity.id', 'Entity.UUID', 'Entity.Pos')]
    clear = setup('/kill @e[type=!player]') + [{'op': 'tick', 'n': 2}]
    ops = setup('/fill 0 219 12 16 219 28 minecraft:stone', '/fill 0 220 12 16 232 28 minecraft:air', '/gamemode creative @s')

    # A killed mob keeps its UUID while it dies, so each one summoned gets its own.
    numbers = itertools.count(1)

    def summon(kind, tag, x, nbt=''):
        return setup(f'/summon {kind} {x}.5 220 20.5 {{NoAI:1b,Silent:1b,Rotation:[0f,0f],Tags:["{tag}"],'
                     f'UUID:[I;{0x81de},0,0,{next(numbers)}]{nbt}}}')

    place = setup('/tp @s 4.5 220 20.5 0 0')
    for kind, nbt in (('pig', ''), ('horse', ''), ('camel', ''), ('strider', ''), ('happy_ghast', ''), ('zombie', ''),
                      ('pig', ',attributes:[{id:"minecraft:scale",base:2d}]'), ('oak_boat', ''), ('bamboo_raft', ''),
                      ('oak_chest_boat', ',Items:[{Slot:3b,id:"minecraft:apple",count:2}]'), ('minecart', ''),
                      ('chest_minecart', ',Items:[{Slot:3b,id:"minecraft:apple",count:2}]'), ('armor_stand', ''),
                      ('item_display', ''), ('cushion', '')):
        ops += place + summon(kind, 'rp_v', 8, nbt)
        # A summoned mob takes its scale in its first tick.
        ops += [{'op': 'tick', 'n': 1}, cmd('/data get entity @s RootVehicle'), cmd(f'/ride @s mount {vehicle}', expect_result=1), pos, *root,
                cmd('/execute if entity @s[nbt={RootVehicle:{}}]', expect_result=1)]
        if 'Items' in nbt:
            ops += [cmd('/data get entity @s RootVehicle.Entity.Items')]
        ops += [{'op': 'tick', 'n': 1}, pos, *root, cmd('/ride @s dismount', expect_result=1),
                cmd('/data get entity @s RootVehicle')] + clear
    # A mob under the player, and one that sat in the boat first and now sits behind.
    for kind in ('oak_boat', 'minecart', 'armor_stand'):
        ops += place + summon(kind, 'rp_v', 8) + summon('pig', 'rp_m', 12)
        ops += [cmd(f'/ride {mob} mount {vehicle}', expect_result=1), cmd(f'/ride @s mount {mob}', expect_result=1), pos,
                *root, cmd('/data get entity @s RootVehicle.Entity.Passengers[0].id'), {'op': 'tick', 'n': 2}, pos] + clear
    ops += place + summon('oak_boat', 'rp_v', 8) + summon('zombie', 'rp_m', 12)
    ops += [cmd(f'/ride {mob} mount {vehicle}', expect_result=1), cmd(f'/ride @s mount {vehicle}', expect_result=1), pos,
            *root, cmd('/data get entity @s RootVehicle.Entity.Passengers[0].id'), {'op': 'tick', 'n': 2}, pos] + clear
    # One command boards two players, and the second sits behind the first. A rider's saved X and Z are the vehicle's,
    # so a marker shows the seat.
    ops += [{'op': 'second_join'}]
    for kind in ('oak_boat', 'bamboo_raft', 'camel', 'happy_ghast'):
        ops += place + setup('/tp Second 4.5 220 22.5 0 0') + summon(kind, 'rp_v', 8)
        ops += [cmd(f'/execute as @a run ride @s mount {vehicle}')]
        for player in ('@s', 'Second'):
            ops += [cmd(f'/execute at {player} run summon marker ~ ~ ~ {{Tags:["rp_at"]}}', expect_result=1),
                    cmd('/data get entity @e[tag=rp_at,limit=1] Pos'), cmd(f'/data get entity {player} Pos'),
                    cmd(f'/data get entity {player} RootVehicle')] + setup('/kill @e[tag=rp_at]')
        ops += clear
    ops += [{'op': 'second_leave'}]
    # The next group starts once the last mobs have finished dying, without what they and the vehicles dropped.
    return ops + [{'op': 'tick', 'n': 25}] + clear + setup(
        '/tp @s 8.5 230 8.5 0 0', '/fill 0 219 12 16 219 28 minecraft:air') + [{'op': 'settle'}, {'op': 'tick', 'n': 2}]
