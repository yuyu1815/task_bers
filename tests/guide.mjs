// Check the same navigation script that ships with the app. Requires only Node.
import {readFileSync, existsSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {runInNewContext} from 'node:vm';
import assert from 'node:assert/strict';

const base = process.argv[2] ? pathToFileURL(process.argv[2]+'/') : new URL('../docs/',import.meta.url);
const html = readFileSync(new URL('guide.html',base),'utf8');
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];
const elements = new Map();
function element() {
  return {
    style:{},classList:{toggle(){}},children:[],dataset:{},open:false,
    append(child){this.children.push(child);},
    scrollIntoView(){},setAttribute(k,v){this[k]=v;},
    showModal(){this.open=true;},close(){this.open=false;}
  };
}
const document = {
  querySelector(key) {
    if (!elements.has(key)) elements.set(key,element());
    return elements.get(key);
  },
  querySelectorAll(key) {return this.querySelector(key.split(' ')[0]).children;},
  createElement:element,addEventListener(k,cb){this[k]=cb;}
};
const context={document};
runInNewContext(script+'\nglobalThis.guide = JSON.stringify({pages,slots,sizes,groups});',context);
const {pages,slots,sizes,groups}=JSON.parse(context.guide);
const $=s=>document.querySelector(s);
const nav=$('nav').children;
const buttons=$('.bar').children;
function imageSize(file){
  const image=readFileSync(new URL(file+'.png',base));
  assert.equal(image.toString('ascii',1,4),'PNG');
  return [image.readUInt32BE(16),image.readUInt32BE(20)];
}
assert.equal(nav.length,40);
assert.equal(buttons.length,16);
assert.equal($('.groups').children.length,8);
assert.deepEqual(imageSize('bar'),[1200,40]);
assert.deepEqual(imageSize('keyboard'),[1200,40]);
assert.equal(new Set(pages.map(p=>p[0])).size,pages.length);
assert.equal(new Set(pages.map(p=>p[1])).size,pages.length);
const key=key=>document.keydown({key,preventDefault(){}});
for (const [i,tab] of nav.entries()) {
  tab.onclick();
  const [label,title,name,[x,y,w,h],keys,items,note]=pages[i];
  assert.equal(tab.hidden,false);
  assert.equal(tab['aria-selected'],true);
  assert.equal(nav.filter(button=>!button.hidden).length,i<30?5:i<36?6:4);
  assert.equal($('h2').textContent,title);
  assert.ok($('#page').textContent.includes(String(i+1).padStart(2,'0')));
  assert.equal($('#picture').src,name+'.png');
  assert.ok($('#picture').alt.includes(label));
  assert.ok(keys.length%2&&items.length===3&&note);
  const dims=imageSize(name);
  assert.deepEqual(dims,sizes[name],name);
  assert.ok(x>=0&&y>=0&&w>0&&h>0&&x+w<=dims[0]&&y+h<=dims[1],label);
  assert.ok(!$('.target').style.cssText.includes('NaN'));
  $('.shot').onclick();
  assert.ok($('dialog').open);
  assert.equal($('dialog img').src,name+'.png');
  key('ArrowRight');
  assert.equal($('h2').textContent,title);
  $('dialog').onclick();
  $('#next').onclick();
  assert.equal($('h2').textContent,pages[(i+1)%pages.length][1]);
  $('#back').onclick();
  assert.equal($('h2').textContent,title);
  key('ArrowLeft');
  assert.notEqual($('h2').textContent,title);
  key('ArrowRight');
  assert.equal($('h2').textContent,title);
}
for(const [g,b] of $('.groups').children.entries()){
  b.onclick();assert.equal($('h2').textContent,pages[groups[g][1]][1]);
}
let pos=0;
for (const [j,b] of buttons.entries()){
  const [x,w,i]=slots[j];
  assert.equal(x,pos);pos+=w;
  b.onclick();
  assert.equal($('h2').textContent,pages[i][1]);
}
assert.equal(pos,1200);
const actual=new URL('../target/shots/buttons.json',import.meta.url);
if (existsSync(actual)) {
  const native=JSON.parse(readFileSync(actual,'utf8'));
  const nonempty=slots.filter(([, ,i])=>i!==10).map(([x,w])=>[x,w]);
  assert.deepEqual(nonempty,native,'Guide hit areas diverged from the Rust layout');
}
for (const [hash,index] of [['#settings',20],['#tray',25],['#mac',28],['#drag',29],
  ['#network',15],['#sound',16],['#control',30],['#battery',31],['#tiles',32],['#power',33],['#maximized',34],['#update',35],
  ['#setup',36],['#capture',37],['#dock',38],['#reopen',39],['#other',0]]) {
  elements.clear();
  runInNewContext(script,{document,location:{hash}});
  assert.equal($('h2').textContent,pages[index][1],hash);
}
console.log(`Verified ${pages.length} guide pages, ${groups.length} sections, zoom, keyboard and ${slots.length} taskbar targets.`);
