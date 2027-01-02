"""`webs above powder snow`: a cobweb forgets a shot's fall before the powder snow that it meets in the same move."""

GROUP = 'webs above powder snow'


def cases(cmd, setup):
    """`WebBlock.entityInside` resets `fallDistance` inside the walk of `Entity.checkInsideBlocks`, and
    `PowderSnowBlock.getEntityInsideCollisionShape` reads it at the next block: the whole block after a short fall,
    else a 0.9 high one, which a shot that lands on top is not inside. Only a shot inside the snow goes out and
    melts it, and then `Projectile.hitTargetOrDeflectSelf` finds no block to hit. Each burning shot goes down onto
    snow: through a cobweb or through air, with a saved fall that is long or short, and over a drop that is itself
    long or short. The last ones are shot with `mob_griefing` off, which keeps the snow."""
    x0, y0, z0 = 9728, 250, 2752
    chunk = [[(x0 >> 4) + dx, (z0 >> 4) + dz] for dx in range(-2, 5) for dz in range(-2, 3)]
    kinds = ['arrow', 'spectral_arrow', 'trident', 'snowball', 'egg', 'ender_pearl', 'splash_potion',
             'small_fireball']
    shots = [(kind, block, fall, drop) for kind in kinds for block in ('cobweb', 'air') for fall in (0, 3)
             for drop in (1.5, 3.5)]
    kept = len(shots)
    shots += [(kind, 'cobweb', 3, 1.5) for kind in ('arrow', 'trident', 'snowball', 'small_fireball')]
    spots = [(x0 + 2 + 4 * (i % 11), z0 + 2 + 4 * (i // 11)) for i in range(len(shots))]

    def look(shown):
        return [cmd(command) for i in shown for command in (
            '/execute if block {} {} {} powder_snow'.format(spots[i][0], y0, spots[i][1]),
            *(f'/data get entity @e[tag=web_snow_{i},limit=1] {path}' for path in ('Pos', 'fall_distance', 'Fire')))]

    ops = [cmd(f'/forceload add {x0} {z0} {x0 + 47} {z0 + 31}', False), {'op': 'wait_chunks', 'chunks': chunk},
           *setup('/gamerule random_tick_speed 0', f'/fill {x0} {y0 - 1} {z0} {x0 + 46} {y0 - 1} {z0 + 26} stone')]
    for i, ((kind, block, fall, drop), (x, z)) in enumerate(zip(shots, spots)):
        if i == kept:
            ops += [{'op': 'tick', 'n': 1}, *look(range(kept)), *setup('/gamerule mob_griefing false')]
        ops += [*setup(f'/setblock {x} {y0} {z} powder_snow', f'/setblock {x} {y0 + 1} {z} {block}'),
                cmd(f'/summon {kind} {x}.5 {y0 + 1 + drop} {z}.5 {{Tags:["web_snow","web_snow_{i}"],Fire:200s,'
                    f'fall_distance:{fall}d,acceleration_power:0d,Motion:[0d,-6d,0d]}}', expect_result=1)]
    for _ in range(3):
        ops += [{'op': 'tick', 'n': 1}, *look(range(len(shots)))]
    return ops + setup('/kill @e[tag=web_snow]', '/kill @e[type=item]',
                       f'/fill {x0} {y0 - 1} {z0} {x0 + 46} {y0 + 1} {z0 + 26} air', '/gamerule random_tick_speed 3',
                       '/gamerule mob_griefing true',
                       f'/forceload remove {x0} {z0} {x0 + 47} {z0 + 31}')
