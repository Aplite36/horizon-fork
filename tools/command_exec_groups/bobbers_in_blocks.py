"""`bobbers in blocks`: cobwebs and powder snow hold a fishing bobber, bubble columns push it and honey slows its slide."""

GROUP = 'bobbers in blocks'

# (name, block of the lower layer, block of the upper layer, height of the cast above the upper layer)
POOLS = [
    ('cobweb', 'cobweb', 'cobweb', 1),
    ('cobweb', 'cobweb', 'cobweb', 8),
    ('powder snow', 'powder_snow', 'powder_snow', 1),
    ('powder snow after a long fall', 'powder_snow', 'powder_snow', 8),
    ('cobweb over powder snow', 'powder_snow', 'cobweb', 8),
    ('rising bubbles', 'bubble_column[drag=false]', 'bubble_column[drag=false]', 1),
    ('sinking bubbles', 'bubble_column[drag=true]', 'bubble_column[drag=true]', 1),
    ('shallow water', 'stone', 'water', 1),
    ('soul sand', 'soul_sand', 'soul_sand', 1),
]


def cases(cmd, setup):
    """`FishingHook.tick` runs `Entity.move` and `applyEffectsFromBlocks`. `WebBlock` and `PowderSnowBlock.entityInside`
    make the bobber stuck for its next move, after a fall over 2.5 blocks powder snow stops it like a floor,
    `Projectile.onInsideBubbleColumn` and `onAboveBubbleColumn` push it, `HoneyBlock.doSlideMovement` slows it along a
    wall, and a collision stops a floating bobber on that axis. Each cast starts from the same seeds. A marker reads
    where the bobber is, every second tick."""
    x0, y0, z0 = 11392, 250, 2752
    x, z, y = x0 + 12, z0 + 4, y0 + 2
    chunks = [[(x0 >> 4) + dx, (z0 >> 4) + dz] for dx in range(-1, 3) for dz in range(-1, 4)]
    clear = f'/fill {x - 4} {y0} {z - 2} {x + 4} {y0 + 14} {z + 20} air strict'
    ops = [cmd(f'/forceload add {x0} {z0} {x0 + 31} {z0 + 47}', False), {'op': 'wait_chunks', 'chunks': chunks},
           *setup('/gamerule random_tick_speed 0', '/gamemode survival @s')]

    def cast(number, height, pitch, blocks, ticks):
        seed = 33080 + number
        out = [*setup('/kill @e[type=marker]', clear,
                      f'/fill {x - 4} {y0} {z - 2} {x + 4} {y0} {z + 20} stone strict', *blocks,
                      f'/setblock {x} {y + height - 1} {z} stone strict', f'/tp @s {x}.5 {y + height} {z}.5 0 {pitch}',
                      '/item replace entity @s weapon.mainhand with fishing_rod'),
               {'op': 'sync_randoms', 'uniquifier': seed, 'entity_id': 21_000_000 + 1000 * number, 'level_seed': seed,
                'player_seed': seed},
               {'op': 'use_item', 'sequence': 2 * number + 1, 'yaw': 0.0, 'pitch': float(pitch)}]
        for _ in range(ticks // 2):
            out += [{'op': 'tick', 'n': 2}, *setup('/kill @e[type=marker]'),
                    cmd('/execute at @e[type=fishing_bobber] run summon marker ~ ~ ~'),
                    cmd('/data get entity @e[type=marker,limit=1] Pos')]
        # Reeling in costs 2 durability on the ground and none in the air.
        return out + [{'op': 'use_item', 'sequence': 2 * number + 2, 'yaw': 0.0, 'pitch': float(pitch)},
                      {'op': 'tick', 'n': 1}, cmd('/data get entity @s SelectedItem')]

    for number, (_, lower, upper, height) in enumerate(POOLS):
        blocks = [f'/fill {x - 4} {level} {z + 1} {x + 4} {level} {z + 20} {block} strict'
                  for level, block in ((y - 1, lower), (y, upper))]
        ops += cast(number, height + 1, 20, blocks, 40)
    wall = [f'/fill {x - 2} {y} {z + 4} {x + 2} {y + 10} {z + 5} honey_block strict']
    ops += cast(len(POOLS), 8, 0, wall, 40)
    return ops + setup('/clear @s', '/kill @e[type=marker]', clear, '/gamemode creative @s',
                       '/tp @s 8.5 230 8.5 0 0', '/gamerule random_tick_speed 3', f'/forceload remove {x0} {z0} {x0 + 31} {z0 + 47}')
