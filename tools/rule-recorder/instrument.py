import re,sys,os
E=sys.argv[1]
WANT={
 'vavbox':'placeVavBoxes hungBoxesNear controlsBoxesNear cutCasings casingOf',
 'endsymbols':'endSymbol roundRisers existingAcross',
 'marks':'readMarks dampersInRunouts',
 'tags':'findTags findTypeTags findCfmLabels linkTags dropOpenEndBySize',
 'sheets':'readSheet kindOf scaleOf',
 'fontorder':'letterScore shapeOf solveOrder',
 'layers':'classOfLayerName layerTree layerShown',
 'systems':'assignSystems sysOfTag',
 'ducts':'wallsOf pairWalls stretchesOf labelStretches sizeLabel sizeLabelsOf leaderOfLabel arrowTip ductSegs labelLeaders onLeaders penLabelSupport leaveOutUnits',
 'notduct':'pipeText pipeLabelOf oneSideDashed closedBox tagBoxOf notDuct notDuctFlags cabinetsOf unitsBeside linesSideBySide linerInside louverOutline instrumentOf lineIndex dashOfLine tagBars',
 'ductgraph':'linkStretches chainRuns offsetsOf markVavs vavPoint',
 'keynotes':'readKeynotes keyedTags',
 'plan':'findRooms',
 'symbols':'findRoundDevices',
 'index':'cropEdges midLeaderPen',
 'schedules':'numOf sizeOf scheduleKind',
 'exports':'facesUnit systemsAcrossFans systemsAtFans teesAtElbows turnsInto connectTerminals flexBack neckSize',
 'spec':'ductSpec',
}
for mod,names in WANT.items():
    p=f'{E}/{mod}.js'
    s=open(p).read()
    if '__rec' in s: continue
    lines=[]
    for n in names.split():
        if re.search(r'^export (?:async )?function '+n+r'\b',s,re.M) or re.search(r'^function '+n+r'\b',s,re.M):
            lines.append(f"{n} = __rec('{mod}', '{n}', {n});")
        else:
            print('not a function declaration:',mod,n)
    s="import { __rec } from './__rec.js';\n"+s+"\n"+"\n".join(lines)+"\n"
    open(p,'w').write(s)
