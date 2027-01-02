"""`SetNameFunction.createResolver`: `set_name` and `set_lore` with an `entity` fill in their text."""

GROUP = 'item modify resolves text'


def cases(cmd, setup):
    """The entity is the source, at its own place, whatever place the command runs at. A text that cannot be
    resolved stays as it is, and so does every text without an `entity`."""
    x, y, z = 9380, 250, 3008
    chunk = [[(x >> 4) + dx, (z >> 4) + dz] for dx in range(-2, 3) for dz in range(-2, 3)]
    pig = '@e[tag=named,name=Hamlet,limit=1]'
    target = f'entity {pig} weapon.mainhand'
    held = f'/data get entity {pig} equipment.mainhand.components'

    def fills(function, *reads, at='', item='stick'):
        return [cmd(f'/item replace {target} with {item}', False),
                cmd(f'/execute as {pig}{at} run item modify {target} {function}'),
                *[cmd(f'{held}."minecraft:{read}"') for read in reads]]

    ops = [cmd(f'/forceload add {x} {z}', False), {'op': 'wait_chunks', 'chunks': chunk}]
    ops += setup('/scoreboard objectives add filled dummy', '/scoreboard players set #five filled 5',
                 '/data merge storage horizon:filled {word:"Boss",list:[1,2],'
                 'part:{score:{name:"#five",objective:"filled"}}}',
                 f'/setblock {x} {y} {z} chest{{Items:[{{Slot:0b,id:"stone",count:1}}]}}',
                 *(f'/summon pig {x}.5 {y + 1 + 3 * n} {z}.5 {{UUID:[I;9,9,3,{n}],Tags:["named"],NoAI:1b,NoGravity:1b,'
                   f'CustomName:{name}}}' for n, name in enumerate(('"Hamlet"', '{text:"Bacon",color:"red"}'))),
                 f'/scoreboard players set {pig} filled 7')
    texts = ['{selector:"@e[tag=named,name=Hamlet]"}', '{selector:"@e[tag=named,sort=nearest]",separator:" + "}',
             '{selector:"@e[tag=named,sort=nearest]",color:"blue"}', '{selector:"@e[tag=nobody]"}',
             '{selector:"@s"}', '{selector:"@e[tag=named,distance=..1]"}',
             '{score:{name:"#five",objective:"filled"}}', '{score:{name:"*",objective:"filled"}}',
             '{score:{name:"#none",objective:"filled"}}',
             '{storage:"horizon:filled",nbt:"word"}', '{storage:"horizon:filled",nbt:"list[]",separator:"-"}',
             '{storage:"horizon:filled",nbt:"part",interpret:true}', '{entity:"@s",nbt:"CustomName"}',
             '{block:"~ ~-1 ~",nbt:"Items[0].id"}', '{text:"a ",extra:[{selector:"@s"}]}',
             '{translate:"chat.type.text",with:[{selector:"@s"},"b"]}',
             '{text:"over",hover_event:{action:"show_text",value:{selector:"@s"}}}',
             '"plain"', '{text:"styled",bold:true}',
             # A score name that matches two entities fails, so the text stays.
             '{score:{name:"@e[tag=named]",objective:"filled"}}']
    for text in texts:
        ops += fills(f'{{type:"set_name",entity:"this",name:{text}}}', 'custom_name')
    for text in texts[:1] + texts[6:7]:
        ops += fills(f'{{type:"set_name",name:{text}}}', 'custom_name')
        ops += fills(f'{{type:"set_name",entity:"this",target:"item_name",name:{text}}}', 'item_name')
    here = '{selector:"@e[tag=named,distance=..1]"}'
    for at in (f'positioned {x} {y + 40} {z}', f'at {pig} positioned ~ ~3 ~'):
        ops += fills(f'{{type:"set_name",entity:"this",name:{here}}}', 'custom_name', at=f' {at}')
    for mode, lines in (('mode:"replace_all"', texts[0]), ('mode:"append"', f'{texts[6]},"b",{texts[9]}'),
                        ('mode:"append"', texts[-1])):
        ops += fills(f'{{type:"set_lore",entity:"this",{mode},lore:[{lines}]}}', 'lore', item='stick[lore=["a"]]')
        ops += fills(f'{{type:"set_lore",{mode},lore:[{lines}]}}', 'lore', item='stick[lore=["a"]]')
    # Inside a list, and on the items that another function runs its modifier on.
    ops += fills(f'[{{type:"set_count",count:2}},{{type:"set_name",entity:"this",name:{texts[0]}}}]', 'custom_name')
    for function, read in ((f'{{type:"set_name",entity:"this",name:{texts[0]}}}', 'custom_name'),
                           (f'{{type:"set_lore",entity:"this",mode:"append",lore:[{texts[6]}]}}', 'lore')):
        ops += fills(f'{{type:"modify_contents",component:"bundle_contents",modifier:{function}}}', 'bundle_contents',
                     item='bundle[bundle_contents=[{id:"stone"}]]')
    # There a name as an entity writes its hover event, a modifier without a name, and data that is no modifier.
    bundle = 'bundle[bundle_contents=[{id:"stone"}]]'
    data = f'{{type:"set_name",entity:"this",name:{texts[0]}}}'
    for function in (f'{{type:"set_lore",entity:"this",mode:"append",lore:[{texts[0]}]}}',
                     '{type:"set_name",entity:"this"}', f'{{type:"set_custom_data",tag:{data}}}',
                     f'{{type:"set_components",components:{{custom_data:{data}}}}}',
                     f'[{data},{{type:"set_count",count:2}}]',
                     f'{{type:"filtered",item_filter:{{}},on_pass:{data}}}',
                     '{type:"sequence",functions:[' * 20 + data + ']}' * 20,
                     '{type:"set_lore",mode:"append",lore:[{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",'
                     'uuid:[I;9,300,70000,0],name:"N"}}]}'):
        ops += fills(f'{{type:"modify_contents",component:"bundle_contents",modifier:{function}}}', 'bundle_contents',
                     item=bundle)
    ops += fills(f'{{type:"set_contents",component:"bundle_contents",entries:[{{type:"item",name:"stone",'
                 f'modifier:{data}}}]}}', 'bundle_contents', item='bundle')
    # A source that is in another dimension than the command, which looks for other entities in its own.
    for text in (*texts[:1], *texts[4:6], texts[7], texts[12]):
        ops += fills(f'{{type:"set_name",entity:"this",name:{text}}}', 'custom_name', at=' in the_nether')
    ops += [cmd(f'/item replace entity {pig} weapon.offhand with stick', False),
            cmd(f'/execute as {pig} run item replace {target} from entity @s weapon.offhand '
                f'{{type:"set_name",entity:"this",name:{texts[0]}}}'),
            cmd(f'{held}."minecraft:custom_name"')]
    return [*ops, *setup('/scoreboard objectives remove filled', '/data remove storage horizon:filled word',
                         '/data remove storage horizon:filled list', '/data remove storage horizon:filled part',
                         '/kill @e[tag=named]', f'/setblock {x} {y} {z} air', '/kill @e[type=item]',
                         f'/forceload remove {x} {z}'), {'op': 'settle'}, {'op': 'tick', 'n': 2}]
