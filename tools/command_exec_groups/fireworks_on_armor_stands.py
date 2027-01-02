"""`fireworks on armor stands`: a rocket's blast breaks the stands it sees, and a shot rocket goes off on what it hits."""

GROUP = 'fireworks on armor stands'

PLAYER = '[I;-1608632253,-450807400,-1786055591,-2146546415]'  # the harness player
PIG = '[I;94,2,0,0]'
STAR = '{shape:"small_ball",colors:[I;1]}'
GEAR = 'equipment:{head:{id:"minecraft:diamond_helmet"},mainhand:{id:"minecraft:stick",count:3}}'

# (stand NBT, rocket offset from the stand's feet, block between the two as offset and id, stars, rocket NBT)
NEAR = (2.0, 1.0)
BLASTS = [
    ('', NEAR, None, 1, ''),
    (GEAR, NEAR, None, 1, ''),
    ('Small:1b', NEAR, None, 1, ''),
    ('NoGravity:1b', NEAR, None, 1, ''),
    ('', NEAR, None, 0, ''),  # no star, no blast
    ('Invisible:1b', NEAR, None, 1, ''),
    ('Marker:1b', NEAR, None, 1, ''),
    ('Invulnerable:1b', NEAR, None, 1, ''),
    ('', (4.9, 0.0), None, 1, ''),
    ('', (5.1, 0.0), None, 1, ''),
    ('', (3.0, 4.1), None, 1, ''),  # 5.08 from the feet, nearer to the head
    ('', (2.0, 1.2), '~1 ~ ~ ~1 ~ ~ stone', 1, ''),  # hides the feet, not the middle
    ('', (2.0, 0.3), '~1 ~1 ~ ~1 ~1 ~ stone', 1, ''),  # hides the head only
    ('', NEAR, '~1 ~ ~-2 ~1 ~3 ~2 stone', 1, ''),
    ('', NEAR, '~1 ~ ~-2 ~1 ~3 ~2 glass', 1, ''),
    ('', NEAR, '~1 ~ ~-2 ~1 ~3 ~2 water', 1, ''),
]
OWNED = [
    ('', NEAR, None, 1, f'Owner:{PIG}'),
    ('', NEAR, None, 1, f'Owner:{PLAYER}'),
    ('Invulnerable:1b', NEAR, None, 1, f'Owner:{PLAYER}'),
    ('', NEAR, None, 1, ''),
]
# What a rocket shot along x meets.
TARGETS = ['armor_stand', 'armor_stand{Invisible:1b}', 'armor_stand{Marker:1b}', 'armor_stand{NoGravity:1b}',
           'oak_boat', 'minecart', 'item_frame{Facing:4b}', 'tnt{fuse:200}', 'item{Item:{id:"minecraft:stone"}}']


def cases(cmd, setup):
    """`FireworkRocketEntity.dealExplosionDamage` hurts every `LivingEntity` within 5 blocks of the rocket whose feet or
    middle it sees, and `ArmorStand.hurtServer` breaks on `#is_explosion`: the equipment drops, the stand does not.
    `Projectile.canHitEntity` lets a shot rocket hit anything pickable, and `onHitEntity` sets it off."""
    x0, y0, z0 = 9728, 250, 9728
    spots = [(x0 + 4 + n % 4 * 14, z0 + 4 + n // 4 * 14) for n in range(16)]
    chunks = [[(x0 >> 4) + dx, (z0 >> 4) + dz] for dx in range(-1, 5) for dz in range(-1, 5)]
    floor = f'/fill {x0} {y0 - 1} {z0} {x0 + 60} {y0 - 1} {z0 + 60} stone'
    clear = setup(f'/kill @e[type=!player,x={x0 - 16},y={y0 - 8},z={z0 - 16},dx=92,dy=40,dz=92]',
                  f'/fill {x0} {y0 - 1} {z0} {x0 + 60} {y0 + 5} {z0 + 60} air')
    ops = [cmd(f'/forceload add {x0 - 16} {z0 - 16} {x0 + 79} {z0 + 79}', False),
           {'op': 'wait_chunks', 'chunks': chunks},
           {'op': 'sync_randoms', 'uniquifier': 9728, 'entity_id': 97_280_000, 'level_seed': 9728}]

    def rocket(at, stars, nbt):
        fireworks = f'{{explosions:[{",".join([STAR] * stars)}]}}'
        item = f'{{id:"minecraft:firework_rocket",components:{{"minecraft:fireworks":{fireworks}}}}}'
        return f'/summon firework_rocket {at} {{{nbt},FireworksItem:{item}}}'.replace('{,', '{')

    def blasts(rows, group):
        out, read = setup(floor), []
        for n, (stand, _, block, _, _) in enumerate(rows):
            x, z = spots[n]
            if block:
                out += setup(f'/execute positioned {x} {y0} {z} run fill {block}')
            nbt = ','.join(filter(None, [f'UUID:[I;94,{group},1,{n}]', stand]))
            out.append(cmd(f'/summon armor_stand {x}.5 {y0} {z}.5 {{{nbt}}}', expect_result=1))
            read += [cmd(f'/execute if entity 0000005e-0000-{group:04x}-0000-0001{n:08x}'),
                     cmd(f'/execute positioned {x} {y0} {z} as @e[type=item,distance=..6,sort=nearest] '
                         'run data get entity @s Item')]
        out.append({'op': 'tick', 'n': 2})
        for n, (_, (away, up), _, stars, nbt) in enumerate(rows):
            x, z = spots[n]
            nbt = ','.join(filter(None, ['LifeTime:0,ShotAtAngle:1b', nbt]))
            out.append(cmd(rocket(f'{x + 0.5 + away:.1f} {y0 + up:.1f} {z}.5', stars, nbt), expect_result=1))
        for _ in range(3):
            out += [{'op': 'tick', 'n': 1}, *read]
        return out + clear

    ops += blasts(BLASTS, 3)
    # `ArmorStand.hurtServer`: without `mob_griefing` a mob's rocket spares the stand. A creative player's breaks an
    # `Invulnerable` one.
    for group, rule, mode in ((4, 'true', 'creative'), (5, 'false', 'creative'), (6, 'false', 'survival')):
        pig = f'/summon pig {x0 + 54}.5 {y0} {z0 + 54}.5 {{UUID:{PIG},NoAI:1b}}'
        ops += setup(floor, f'/gamerule mob_griefing {rule}', f'/gamemode {mode}', pig)
        ops += blasts(OWNED, group)
    ops += setup('/gamerule mob_griefing true', '/gamemode survival', floor)

    read = []
    for n, target in enumerate(TARGETS):
        x, z = spots[n]
        kind, _, nbt = target.partition('{')
        if kind == 'item_frame':
            ops += setup(f'/setblock {x + 1} {y0} {z} stone')
        nbt = ','.join(filter(None, [f'UUID:[I;94,7,1,{n}]', nbt.removesuffix('}')]))
        ops.append(cmd(f'/summon {kind} {x}.5 {y0} {z}.5 {{{nbt}}}', expect_result=1))
        read += [cmd(f'/execute if entity 0000005e-0000-0007-0000-0001{n:08x}'),
                 cmd(f'/data get entity 0000005e-0000-0008-0000-0001{n:08x} Pos')]
    ops.append({'op': 'tick', 'n': 2})
    for n in range(len(TARGETS)):
        x, z = spots[n]
        shot = f'UUID:[I;94,8,1,{n}],LifeTime:40,ShotAtAngle:1b,LeftOwner:1b,Motion:[0.8d,0d,0d]'
        ops.append(cmd(rocket(f'{x - 3}.5 {y0 + 0.4} {z}.5', 1, shot), expect_result=1))
    for _ in range(8):
        ops += [{'op': 'tick', 'n': 1}, *read]
    return [*ops, *clear, *setup(f'/forceload remove {x0 - 16} {z0 - 16} {x0 + 79} {z0 + 79}')]
