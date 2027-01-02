"""Blocks in entity data whose ids leave `minecraft:` out."""

GROUP = 'entity block ids without namespace'
FIELDS = {
    'block_display': 'block_state',
    'tnt': 'block_state',
    'enderman': 'carriedBlockState',
    'minecart': 'DisplayState',
    'arrow': 'inBlockState',
    'trident': 'inBlockState',
    'falling_block': 'BlockState',
}
ID = 0x5db1
# `~` is where the namespace goes.
STATES = (
    '"~stone"',
    '{id:"~stone"}',
    '{id:"~oak_log",properties:{axis:"x"}}',
    '{id:"~oak_log",properties:{axis:"y"}}',
)
# No block is read from any of these.
UNREADABLE = ('"no_such_block"', '"Stone"', '"oak_log[axis=x]"', '{name:"stone"}', '{Name:"stone"}')


def cases(cmd, setup):
    """`BlockState.CODEC` reads the id with `Identifier.parse`, and the entity saves the block it read."""
    chunk = 1060
    at = chunk * 16 + 8
    spellings = [state.replace('~', namespace) for state in STATES for namespace in ('', ':', 'minecraft:')]
    ops = setup(f'/forceload add {at} {at}', f'/tp @s {at}.5 230 {at}.5')
    ops += [{'op': 'wait_chunks', 'chunks': [[chunk, chunk]]}, {'op': 'settle'}]
    count = 0
    for kind, field in FIELDS.items():
        for state in (*spellings, *UNREADABLE):
            count += 1
            uuid = f'{ID:08x}-0000-0000-0000-{count:012x}'
            ops += setup(f'/summon {kind} {at}.5 200 {at}.5 {{UUID:[I;{ID},0,0,{count}],NoGravity:1b,NoAI:1b,{field}:{state}}}')
            ops.append(cmd(f'/data get entity {uuid} {field}'))
            # An unreadable block in `/data merge` is another gap.
            if state in spellings:
                ops += [*setup(f'/data merge entity {uuid} {{{field}:"minecraft:dirt"}}'),
                        cmd(f'/data merge entity {uuid} {{{field}:{state}}}'), cmd(f'/data get entity {uuid} {field}')]
            ops += setup(f'/tp {uuid} {at} -200 {at}', f'/kill {uuid}')
        ops.append({'op': 'tick', 'n': 22})
    return ops + setup('/tp @s 8.5 230 8.5 0 0', f'/forceload remove {at} {at}') + [
        {'op': 'settle'}, {'op': 'tick', 'n': 2}]  # the next group's mobs then tick on time
