 function tileMap(items,w,h) {
   if (!items.length || w<=0 || h<=0) return []
   var total=items.reduce(function(a,r){return a+Math.max(0,Number(r.bytes)||0)},0)
   var floor=Math.min(900,w*h/items.length*0.75), rest=w*h-floor*items.length
   var nodes=items.map(function(r,i){return {r:r,i:i,a:floor+rest*(total?Math.max(0,Number(r.bytes)||0)/total:1/items.length)}})
   nodes.sort(function(a,b){return b.a-a.a})
   var out=[]
   function split(ns,x,y,ww,hh){
     if(ns.length===1){out.push({r:ns[0].r,i:ns[0].i,x:x,y:y,w:ww,h:hh});return}
     var sum=ns.reduce(function(a,n){return a+n.a},0), k=1, part=ns[0].a
     while(k<ns.length-1 && Math.abs(sum/2-part-ns[k].a)<Math.abs(sum/2-part)){part+=ns[k].a;k++}
     var f=part/sum
     if(ww>=hh){split(ns.slice(0,k),x,y,ww*f,hh);split(ns.slice(k),x+ww*f,y,ww*(1-f),hh)}
     else{split(ns.slice(0,k),x,y,ww,hh*f);split(ns.slice(k),x,y+hh*f,ww,hh*(1-f))}
   }
   split(nodes,0,0,w,h);return out
 }

const assert=require('node:assert/strict');
for(const n of [1,2,6,200,1000]){for(const w of [320,1200]){const h=Math.max(220,Math.ceil(n*3600/w));const rows=Array.from({length:n},(_,i)=>({bytes:i===0?1e15:i%2?0:1}));const t=tileMap(rows,w,h);assert.equal(t.length,n);assert.ok(t.every(r=>r.w>0&&r.h>0&&r.x>=0&&r.y>=0&&r.x+r.w<=w+1e-7&&r.y+r.h<=h+1e-7));assert.ok(Math.abs(t.reduce((a,r)=>a+r.w*r.h,0)-w*h)<1e-5);for(let i=0;i<n;i++)for(let j=i+1;j<n;j++){let a=t[i],b=t[j];assert.ok(Math.min(a.x+a.w,b.x+b.w)-Math.max(a.x,b.x)<1e-7||Math.min(a.y+a.h,b.y+b.h)-Math.max(a.y,b.y)<1e-7)}}}assert.equal(tileMap([],100,100).length,0);console.log('PASS: 10 layouts + empty, bounds, area, overlap, zero sizes');
