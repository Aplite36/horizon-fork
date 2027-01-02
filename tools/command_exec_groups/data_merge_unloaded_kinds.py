"""`/data` writes to an ender dragon, an end crystal, a cushion and an ominous item spawner."""

GROUP = 'data merge dragon crystal cushion spawner'
# Keys every entity reads in `Entity.load`.
COMMON = ('{Silent:1b}', '{CustomName:"Bob",CustomNameVisible:1b}', '{Glowing:1b}', '{Invulnerable:1b}', '{NoGravity:1b}',
          '{Tags:["merged","two"]}', '{data:{label:"kept"}}', '{TicksFrozen:30}', '{HasVisualFire:1b}')
READ = ('Silent', 'CustomName', 'CustomNameVisible', 'Glowing', 'Invulnerable', 'NoGravity', 'Tags', 'data',
        'TicksFrozen', 'HasVisualFire')
KINDS = {
    'ender_dragon': (1, 'Health:150f,DragonPhase:10', (
        '{Health:50f}', '{Health:1000f}', '{DragonPhase:3}', '{DragonPhase:3}', '{DragonPhase:10,DragonDeathTime:5}',
        '{sitting_damage_received:12f}', '{PersistenceRequired:1b}', '{LeftHanded:1b}', '{NoAI:1b}',
        '{attributes:[{id:"minecraft:max_health",base:80d}]}', '{Health:500f}',
        '{equipment:{head:{id:"minecraft:stone",count:1}}}', '{equipment:{}}'),
        ('Health', 'DragonPhase', 'DragonDeathTime', 'sitting_damage_received', 'PersistenceRequired', 'LeftHanded',
         'NoAI', 'equipment')),
    'end_crystal': (2, '', (
        '{ShowBottom:0b}', '{beam_target:[I;8,190,8]}', '{beam_target:"bad"}', '{Fire:40s}'),
        ('ShowBottom', 'beam_target', 'Fire')),
    'cushion': (3, 'color:"red"', ('{color:"blue"}', '{color:"no_such"}', '{Fire:40s}'), ('color', 'block_pos', 'Fire')),
    'ominous_item_spawner': (4, 'spawn_item_after_ticks:5000L,item:{id:"minecraft:stone",count:1}', (
        '{spawn_item_after_ticks:6000L}', '{item:{id:"minecraft:dirt",count:3}}', '{item:"bad"}'),
        ('spawn_item_after_ticks', 'item')),
}


def cases(cmd, setup):
    """`EntityDataAccessor.setData` is `Entity.load` on the resident entity, whatever its kind: each key written is read
    back, the UUID stays and data that changes nothing is refused."""
    chunk = 940
    at = chunk * 16 + 8
    ops = setup('/tick freeze', f'/forceload add {at - 32} {at - 32} {at + 31} {at + 31}')
    ops += [{'op': 'wait_chunks', 'chunks': [[x, z] for x in range(chunk - 2, chunk + 2) for z in range(chunk - 2, chunk + 2)]},
            {'op': 'settle'}, *setup(f'/fill {at - 3} 199 {at - 3} {at + 3} 199 {at + 3} stone')]
    for kind, (number, start, edits, fields) in KINDS.items():
        uuid = f'00005da7-0000-0000-0000-{number:012x}'
        ints = f'UUID:[I;{0x5da7},0,0,{number}]'

        def read(*keys, uuid=uuid):
            return [cmd(f'/data get entity {uuid} {key}') for key in keys]

        ops += setup(f'/summon {kind} {at}.5 200 {at}.5 {{{",".join(filter(None, (ints, start)))}}}')
        for edit in COMMON:
            ops.append(cmd(f'/data merge entity {uuid} {edit}'))
        ops += read(*READ)
        ops += [cmd(f'/execute if entity @e[tag=merged,type={kind}]'), cmd(f'/data merge entity {uuid} {{Silent:1b}}')]
        for edit in edits:
            ops += [cmd(f'/data merge entity {uuid} {edit}'), *read(*fields)]
            if 'attributes' in edit:
                ops += read('attributes[{id:"minecraft:max_health"}].base')
        # Horizon's dragon keeps no pitch, `OnGround` or `fall_distance`.
        dragon = kind == 'ender_dragon'
        turn, ground = ('{Rotation:[450f,0f]}', ()) if dragon else ('{Rotation:[450f,20f]}', ('{OnGround:1b,fall_distance:3d}',))
        for edit in (f'{{Pos:[{at + 1}.5d,201d,{at + 2}.5d]}}', turn, '{Motion:[0.1d,11d,-0.2d]}',
                     *ground, '{UUID:[I;1,2,3,4]}'):
            ops += [cmd(f'/data merge entity {uuid} {edit}'),
                    *read('Pos', 'Rotation', 'Motion', 'OnGround', 'fall_distance', 'UUID')]
        ops += [cmd(f'/data modify entity {uuid} CustomName set value "Ann"'), *read('CustomName'),
                cmd(f'/say hello @e[type={kind},tag=merged]')]
        for key in ('CustomName', 'Silent', 'Tags', 'data', 'TicksFrozen', 'Glowing', 'Pos[3]'):
            ops += [cmd(f'/data remove entity {uuid} {key}'), *read(key)]
        ops += [cmd(f'/execute store result entity {uuid} Motion[0] double 0.01 run data get entity {uuid} Pos[1]'),
                *read('Motion'), *setup(f'/kill {uuid}')]
    return ops + setup(f'/fill {at - 3} 199 {at - 3} {at + 3} 199 {at + 3} air', '/forceload remove all', '/tick unfreeze')
