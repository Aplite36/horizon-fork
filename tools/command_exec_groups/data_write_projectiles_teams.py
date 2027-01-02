"""`data write projectiles teams`: `/data` writes to fireballs, skulls, wind charges and thrown items, and `Team` on any entity."""

GROUP = 'data write projectiles teams'
# Keys `Entity.load` and `Projectile.readAdditionalSaveData` read for every projectile.
COMMON = ('Fire:100s', 'Air:7s', 'HasVisualFire:1b', 'fall_distance:3d', 'LeftOwner:1b', 'HasBeenShot:1b', 'NoGravity:0b',
          'Owner:[I;1,2,3,4]', 'Motion:[0d,0.5d,0d]', 'Rotation:[30f,10f]', 'PortalCooldown:50', 'Silent:1b',
          'Glowing:1b', 'Invulnerable:1b', 'TicksFrozen:30', 'CustomName:"hi"', 'data:{a:1}')
HURTING = ('acceleration_power:0.5d',)
ITEM = ('Item:{id:"minecraft:diamond",count:3}',)
KINDS = {
    'fireball': (*HURTING, *ITEM, 'ExplosionPower:5b', 'ExplosionPower:300'),
    'small_fireball': (*HURTING, *ITEM),
    'dragon_fireball': HURTING,
    'wither_skull': (*HURTING, 'dangerous:1b'),
    'wind_charge': HURTING,
    'breeze_wind_charge': HURTING,
    'snowball': ITEM,
    'egg': ITEM,
    'ender_pearl': ITEM,
    'experience_bottle': ITEM,
    'splash_potion': ITEM,
    'llama_spit': (),
    'shulker_bullet': ('Steps:9', 'TXD:0.5d', 'Dir:2b', 'Target:[I;1,2,3,4]'),
}
TEAMED = ('pig', 'armor_stand', 'oak_boat', 'item', 'arrow', 'fireball', 'tnt', 'minecart', 'item_frame', 'experience_orb',
          'text_display', 'trident', 'firework_rocket', 'end_crystal', 'falling_block', 'marker', 'area_effect_cloud')


def cases(cmd, setup):
    """`EntityDataAccessor.setData` is `Entity.load` on the resident entity: each key is read, and `Team` joins."""
    chunk = 960
    at = chunk * 16 + 8
    ops = setup('/tick freeze', f'/forceload add {at - 32} {at - 32} {at + 31} {at + 31}')
    ops += [{'op': 'wait_chunks', 'chunks': [[x, z] for x in range(chunk - 2, chunk + 2) for z in range(chunk - 2, chunk + 2)]},
            {'op': 'settle'}]
    one = '@e[tag=written,limit=1]'

    def spawn(kind, data=''):
        return setup(f'/summon {kind} {at}.5 200 {at}.5 {{Tags:["written"],NoGravity:1b{data}}}')

    def read(*keys):
        return [cmd(f'/data get entity {one} {key}') for key in keys]

    for kind, own in KINDS.items():
        edits = (*COMMON, *own)
        # Each write leaves the ones before it as they were.
        ops += spawn(kind)
        for edit in edits:
            key = edit.split(':')[0]
            ops += [cmd(f'/data merge entity {one} {{{edit}}}'), *read(key)]
        ops += read(*dict.fromkeys(edit.split(':')[0] for edit in edits))
        ops += [cmd(f'/data modify entity {one} Fire set value 20s'), *read('Fire')]
        # A key that is gone reads as the entity type's own value.
        for key in dict.fromkeys(edit.split(':')[0] for edit in (*own, 'Air', 'Owner', 'LeftOwner', 'HasVisualFire')):
            ops += [cmd(f'/data remove entity {one} {key}'), *read(key)]
        ops += [cmd(f'/data remove entity {one} Pos'), *setup(f'/kill {one}', '/kill @e[tag=written]')]

    # The entity the `Owner` names, a player or a mob.
    ops += setup(f'/summon pig {at}.5 200 {at}.5 {{Tags:["shooter"],NoAI:1b,NoGravity:1b}}')
    for kind in ('fireball', 'wither_skull', 'snowball'):
        ops += spawn(kind)
        for owner, now in (('@s', 'player'), ('@e[tag=shooter,limit=1]', 'pig')):
            ops += [cmd(f'/data modify entity {one} Owner set from entity {owner} UUID'),
                    cmd(f'/execute as {one} on origin if entity @s[type={now}]', expect_result=1)]
        ops += [cmd(f'/data remove entity {one} Owner'), cmd(f'/execute as {one} on origin if entity @s'),
                *setup(f'/kill {one}')]
    ops += setup('/kill @e[tag=shooter]')

    ops += setup('/team add written_a', '/team add written_b')
    for kind in TEAMED:
        ops += [*spawn(kind, ',Item:{id:"minecraft:stone",count:1}' if kind == 'item' else ''),
                cmd(f'/data merge entity {one} {{Team:"written_a"}}'), cmd(f'/execute if entity @e[tag=written,team=written_a]', expect_result=1),
                *read('Team'),
                cmd(f'/data modify entity {one} Team set value "written_b"'),
                cmd(f'/execute if entity @e[tag=written,team=written_b]', expect_result=1),
                # No such team: the entity keeps the one it has.
                cmd(f'/data merge entity {one} {{Team:"written_none"}}'), cmd(f'/data merge entity {one} {{Team:5}}'),
                cmd(f'/execute if entity @e[tag=written,team=written_b]', expect_result=1), *read('Team'),
                *setup(f'/kill {one}')]
    ops += setup('/team remove written_a', '/team remove written_b')

    for state in ('{Name:"minecraft:stone"}', '{Name:"minecraft:nope"}', '5'):
        ops += [*spawn('falling_block'), cmd(f'/data merge entity {one} {{BlockState:{state}}}'), *read('BlockState'),
                *setup(f'/kill {one}')]

    # A bigger `ExplosionPower` digs a bigger hole.
    ops += setup(f'/fill {at - 7} 190 {at - 7} {at + 7} 196 {at + 7} dirt', '/gamerule block_drops false')
    ops += [*spawn('fireball', ',Motion:[0d,-0.5d,0d],acceleration_power:0d'),
            cmd(f'/data merge entity {one} {{ExplosionPower:5b}}'), *setup('/tick step 20'), {'op': 'tick', 'n': 22},
            cmd(f'/execute unless entity {one}', expect_result=1),
            cmd(f'/execute if block {at} 193 {at} air', expect_result=1),
            *setup(f'/fill {at - 7} 190 {at - 7} {at + 7} 196 {at + 7} air', '/gamerule block_drops true')]
    return ops + setup('/kill @e[tag=written]', '/tick unfreeze', '/forceload remove all')
