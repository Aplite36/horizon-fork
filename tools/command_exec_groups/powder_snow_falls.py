"""`powder snow falls`: powder snow slows carts and holds up vehicles and projectiles that fell far."""

GROUP = 'powder snow falls'


def cases(cmd, setup):
    """`PowderSnowBlock.entityInside` holds every entity that is not living (`makeStuckInBlock`), which forgets its
    fall, and `getCollisionShape` gives any entity whose `fallDistance` is over 2.5 a 0.9 high block to land on. Each
    entity falls on snow five blocks deep: from just above it (it sinks slowly, and must not land on the snow below for
    the way it sank), from six blocks above it (it lands on top, and a projectile hits it), or with a saved fall."""
    x0, y0, z0 = 9408, 250, 2752
    top = y0 + 5
    chunk = [[(x0 >> 4) + dx, (z0 >> 4) + dz] for dx in range(-2, 5) for dz in range(-2, 3)]
    kinds = ['minecart', 'chest_minecart', 'tnt_minecart', 'oak_boat', 'arrow', 'spectral_arrow', 'trident', 'snowball',
             'ender_pearl', 'small_fireball{acceleration_power:0d}', 'shulker_bullet',
             'firework_rocket{LifeTime:100,ShotAtAngle:1b,Motion:[0.0d,-0.6d,0.0d]}']
    drops = [(kind, height, fall) for kind in kinds for height, fall in ((0.2, 0), (2, 0), (6, 0), (0.5, 3))]
    spots = [(x0 + 2 + 3 * (i % 12), z0 + 2 + 3 * (i // 12)) for i in range(len(drops))]
    ops = [cmd(f'/forceload add {x0} {z0} {x0 + 40} {z0 + 15}', False), {'op': 'wait_chunks', 'chunks': chunk},
           *setup('/gamerule random_tick_speed 0', f'/fill {x0} {y0 - 1} {z0} {x0 + 38} {y0 - 1} {z0 + 14} stone',
                  f'/fill {x0} {y0} {z0} {x0 + 38} {top - 1} {z0 + 14} powder_snow')]
    for i, ((kind, height, fall), (x, z)) in enumerate(zip(drops, spots)):
        name, _, nbt = kind.partition('{')
        nbt = f'{{Tags:["snow_fall","snow_fall_{i}"],fall_distance:{fall}d' + (',' + nbt if nbt else '}')
        ops.append(cmd(f'/summon {name} {x}.5 {top + height} {z}.5 {nbt}', expect_result=1))
    for ticks in (1, 1, 1, 1, 1, 1, 2, 2, 4, 6, 10, 30):
        ops.append({'op': 'tick', 'n': ticks})
        for i in range(len(drops)):
            ops += [cmd(f'/data get entity @e[tag=snow_fall_{i},limit=1] {path}') for path in ('Pos', 'fall_distance')]
    return ops + setup('/kill @e[tag=snow_fall]', '/kill @e[type=item]',
                       f'/fill {x0} {y0 - 1} {z0} {x0 + 38} {top} {z0 + 14} air', '/gamerule random_tick_speed 3',
                       f'/forceload remove {x0} {z0} {x0 + 40} {z0 + 15}')
