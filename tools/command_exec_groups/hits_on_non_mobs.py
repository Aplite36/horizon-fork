"""`enchanted hits on non-mobs`: a player's Fire Aspect and Knockback act on armor stands, boats and minecarts."""

GROUP = 'enchanted hits on non-mobs'

WEAPONS = [
    'stick',
    'stick[enchantments={fire_aspect:2}]',
    'stick[enchantments={knockback:2}]',
    'stick[enchantments={fire_aspect:1,knockback:1}]',
    'netherite_sword[enchantments={fire_aspect:2}]',  # breaks a boat or minecart, a TNT one too
    'stick[enchantments={fire_aspect:2,knockback:2}]',  # with WEAKNESS: no damage, so nothing happens
]
WEAKNESS = len(WEAPONS) - 1
NETHERITE = 'equipment:{chest:{id:"netherite_chestplate",count:1}}'
FIRE_PROTECTION = ('equipment:{chest:{id:"diamond_chestplate",count:1,'
                   'components:{enchantments:{fire_protection:4}}}}')
TARGETS = [
    ('armor_stand', ''),
    ('armor_stand', NETHERITE),
    ('armor_stand', FIRE_PROTECTION),
    ('armor_stand', 'TicksFrozen:100'),
    ('armor_stand', 'Fire:300s'),
    ('armor_stand', 'Invulnerable:1b'),
    ('oak_boat', ''),
    ('minecart', 'TicksFrozen:100'),
    ('tnt_minecart', ''),
]


def cases(cmd, setup):
    """`Player.attack` runs `causeExtraKnockback` (`LivingEntity.knockback`, or `Entity.push` on a vehicle) and
    `EnchantmentHelper.doPostAttackEffects` on whatever it hurt. The player stands still and
    looks 30 degrees past each target, which the push follows."""
    x0, y0, z0 = 9200, 250, 9200
    x, z = x0 + 16, z0 + 12
    chunks = [[(x0 >> 4) + dx, (z0 >> 4) + dz] for dx in range(-1, 4) for dz in range(-1, 4)]
    ops = [cmd(f'/forceload add {x0 - 16} {z0 - 16} {x0 + 47} {z0 + 47}', False),
           {'op': 'wait_chunks', 'chunks': chunks},
           *setup(f'/fill {x0} {y0 - 1} {z0} {x0 + 32} {y0 - 1} {z0 + 32} stone',
                  f'/tp @s {x}.5 {y0} {z}.5 30 0', '/gamemode survival @s'),
           {'op': 'tick', 'n': 5}]
    clear = f'/kill @e[type=!player,x={x0 - 16},y={y0 - 8},z={z0 - 16},dx=63,dy=24,dz=63]'
    for w, weapon in enumerate(WEAPONS):
        if w == WEAKNESS:
            ops += setup('/effect give @s weakness infinite 0 true')
        for n, (kind, nbt) in enumerate(TARGETS):
            uuid = f'0000005c-0000-{w:04x}-0000-{n:012x}'
            tag = ','.join(filter(None, [f'UUID:[I;92,{w},0,{n}]', nbt]))
            ops += [*setup(f'/summon {kind} {x}.5 {y0} {z + 2}.5 {{{tag}}}',
                           f'/item replace entity @s weapon.mainhand with {weapon}'),
                    {'op': 'player_loop', 'n': 40, 'label': 'recover attack strength'},
                    cmd(f'/tp {uuid} {x}.5 {y0} {z + 2}.5', False),
                    {'op': 'player_click', 'player': 'Player', 'uuid': uuid, 'click': 'attack'}]
            for ticks in (0, 1, 5):
                ops += [{'op': 'tick', 'n': ticks}] if ticks else []
                ops += [cmd(f'/data get entity {uuid} {field}') for field in ('Motion', 'Pos', 'Fire', 'TicksFrozen')]
            if kind == 'tnt_minecart':
                ops.append(cmd(f'/data get entity {uuid} fuse'))
            ops += setup(clear, clear)
    return ops + setup('/effect clear @s', '/item replace entity @s weapon.mainhand with air', '/gamemode creative @s',
                       f'/fill {x0} {y0 - 1} {z0} {x0 + 32} {y0 - 1} {z0 + 32} air',
                       f'/forceload remove {x0 - 16} {z0 - 16} {x0 + 47} {z0 + 47}')
