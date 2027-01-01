"""`ride any entity`: `/ride` seats a player on every kind of entity that is saved, and sets them down again."""

GROUP = 'ride any entity'

KINDS = [(kind, '') for kind in (
    'cushion', 'end_crystal', 'arrow', 'trident', 'snowball', 'egg', 'experience_bottle', 'ender_pearl', 'wind_charge',
    'shulker_bullet', 'llama_spit', 'fireball', 'small_fireball', 'dragon_fireball', 'wither_skull', 'ender_dragon',
    'item_frame', 'painting', 'evoker_fangs')]
# The oracle's player picks nothing up, so nothing here may be used up by a touch.
KINDS += [('item', 'Item:{id:"stone",count:1},PickupDelay:32767s'), ('experience_orb', 'Count:30000,Value:1'),
          ('firework_rocket', 'LifeTime:400'), ('area_effect_cloud', 'Duration:400'), ('tnt', 'fuse:400s'),
          ('falling_block', 'BlockState:{Name:"stone"},Time:1')]


def cases(cmd, setup):
    """`Entity.startRiding` refuses only a vehicle that is never saved or takes no passenger (`couldAcceptPassenger`).
    `Entity.positionRider` seats the player on the type's passenger attachment, and `LivingEntity.dismountVehicle`
    puts them on top of the vehicle's box, or up to the height of one that was removed."""
    vehicle, mob = '@e[tag=ra_v,limit=1]', '@e[tag=ra_m,limit=1]'
    pos = cmd('/data get entity @s Pos')
    floor = '/fill 0 219 12 16 219 28 minecraft:'
    ops = setup('/fill 0 219 12 16 232 28 minecraft:air', floor + 'stone', '/gamemode creative @s')

    def board(kind, nbt):
        extra = f',{nbt}' if nbt else ''
        return setup('/tp @s 4.5 220 20.5',
                     f'/summon {kind} 8.5 220 20.5 {{NoGravity:1b,NoAI:1b,Tags:["ra_v"]{extra}}}') + [
            cmd(f'/ride @s mount {vehicle}', expect_result=1), {'op': 'tick', 'n': 2}, pos]

    clear = setup('/kill @e[type=!player]') + [{'op': 'tick', 'n': 2}]
    for kind, nbt in KINDS:
        ops += board(kind, nbt)
        ops += [cmd(f'/ride @s mount {vehicle}'),
                cmd(f'/execute as {vehicle} on passengers if entity @s[type=player]', expect_result=1),
                cmd('/ride @s dismount', expect_result=1), pos]
        if kind == 'experience_orb':
            # It flies on, and a mob that ticks before its vehicle follows a tick late.
            ops += clear
            continue
        ops += setup('/summon pig 12.5 220 20.5 {NoAI:1b,Silent:1b,Tags:["ra_m"]}')
        ops += [cmd(f'/ride {mob} mount {vehicle}', expect_result=1), {'op': 'tick', 'n': 2},
                cmd(f'/data get entity {mob} Pos')] + clear
    # A mob that has a vehicle attachment of its own gets off on top, not where it sat.
    for kind in ('cushion', 'tnt', 'item'):
        ops += setup(f'/summon {kind} 8.5 220 20.5 {{NoGravity:1b,Tags:["ra_v"],{dict(KINDS)[kind]}}}'.replace(',}', '}'),
                     '/summon zombie 12.5 220 20.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["ra_m"]}')
        ops += [cmd(f'/ride {mob} mount {vehicle}', expect_result=1), {'op': 'tick', 'n': 2},
                cmd(f'/data get entity {mob} Pos'), cmd(f'/ride {mob} dismount', expect_result=1),
                cmd(f'/data get entity {mob} Pos')] + clear
    # A vehicle that goes away sets its rider down: a seat on a flat one is below the floor.
    for kind in ('item', 'arrow', 'firework_rocket', 'end_crystal', 'cushion'):
        ops += board(kind, dict(KINDS)[kind])
        ops += [*setup(f'/kill {vehicle}'), {'op': 'tick', 'n': 3}, pos] + clear
    for kind in ('marker', 'ominous_item_spawner'):
        ops += setup(f'/summon {kind} 8.5 220 20.5 {{Tags:["ra_v"]}}')
        ops += [cmd(f'/ride @s mount {vehicle}')] + clear
    return ops + setup('/tp @s 4.5 220 20.5', floor + 'air')
