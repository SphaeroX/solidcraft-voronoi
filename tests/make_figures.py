# own test models from signed distance fields -> marching tetrahedra -> ASCII STL (closed by construction)
import numpy as np,sys,os
from concurrent.futures import ProcessPoolExecutor
D=os.path.dirname(os.path.abspath(__file__))
def smin(a,b,k): h=np.clip(.5+.5*(b-a)/k,0,1); return b+(a-b)*h-k*h*(1-h)
def ell(P,c,r): 
    q=[(P[i]-c[i])/r[i] for i in range(3)]; k=np.sqrt(sum(x*x for x in q)); k2=np.sqrt(sum((q[i]/r[i])**2 for i in range(3)))+1e-9; return k*(k-1)/k2
def cap(P,a,b,ra,rb):
    a,b=np.array(a,float),np.array(b,float); e=b-a; t=np.clip(sum((P[i]-a[i])*e[i] for i in range(3))/(e@e),0,1)
    return np.sqrt(sum((P[i]-a[i]-t*e[i])**2 for i in range(3)))-(ra+(rb-ra)*t)
def owl(P):
    x,y,z=P; X=(np.abs(x),y,z)
    d=ell(P,(0,0,38),(26,22,38)); d=smin(d,ell(P,(0,-2,76),(24,20,19)),8)
    d=smin(d,cap(X,(13,0,86),(21,1,103),8,1.8),6); d=smin(d,ell(X,(27,3,42),(7,15,28)),4)
    d=smin(d,ell(X,(10,-19,78),(9,5,9)),2); d=smin(d,cap(P,(0,-20,73),(0,-27,67),4,1.6),2); d=smin(d,ell(X,(11,-12,4),(8,12,6)),4)
    return np.maximum(d,-z)
def cat(P):
    x,y,z=P; X=(np.abs(x),y,z)
    d=ell(P,(0,6,24),(20,24,25)); d=smin(d,ell(P,(0,-4,44),(14,14,22)),10); d=smin(d,ell(P,(0,-8,72),(17,15,14)),6)
    d=smin(d,ell(P,(0,-21,68),(7,6,5)),4); d=smin(d,cap(X,(10,-7,82),(13,-6,95),6,1.5),3)
    d=smin(d,cap(X,(8,-14,40),(8,-18,4),6,5),5); d=smin(d,ell(X,(9,-22,4),(6,9,5)),3); d=smin(d,ell(X,(17,4,10),(9,16,11)),5)
    for a,b in [((0,28,8),(22,34,6)),((22,34,6),(36,18,6)),((36,18,6),(36,0,8))]: d=smin(d,cap(P,a,b,5.5,5),3)
    return np.maximum(d,-z)
def chair(P): # one flowing shell: seat, back, leg loop
    x,y,z=P; pts=[(0,-30,6),(0,-34,20),(0,-32,42),(0,-10,40),(0,14,42),(0,26,60),(0,33,88),(0,34,108)]
    w=[26,24,27,30,30,29,26,20]; d=None
    def seg(a,b,wa,wb):
        a,b=np.array(a[1:],float),np.array(b[1:],float); e=b-a; t=np.clip(((y-a[0])*e[0]+(z-a[1])*e[1])/(e@e),0,1)
        q=np.sqrt((y-a[0]-t*e[0])**2+(z-a[1]-t*e[1])**2); W=wa+(wb-wa)*t; u=np.maximum(np.abs(x)-W+7,0); return np.sqrt(q*q+u*u)-7+0*z
    for i in range(7): s=seg(pts[i],pts[i+1],w[i],w[i+1]); d=s if d is None else smin(d,s,9)
    d=smin(d,seg((0,14,40),(0,24,20),24,24),9); d=smin(d,seg((0,24,20),(0,30,5),24,26),9)
    return np.maximum(d,-z)
def vase(P):
    x,y,z=P; h=np.clip(z/120,0,1); r=22+14*np.sin(h*np.pi*1.15+.35)+6*h**6; a=np.arctan2(y,x)+h*1.6
    q=np.sqrt(x*x+y*y); return np.maximum((q-r*(1+.07*np.cos(5*a)))*.85,np.abs(z-60)-60)
def bust(P):
    x,y,z=P; X=(np.abs(x),y,z)
    d=ell(P,(0,0,92),(19,23,27)); d=smin(d,ell(P,(0,-8,76),(13,15,14)),7); d=smin(d,cap(P,(0,3,74),(0,5,38),11.5,13),7)
    d=smin(d,ell(X,(20,6,26),(24,15,14)),12); d=smin(d,ell(P,(0,2,16),(30,17,20)),9); d=smin(d,cap(P,(0,-21,94),(0,-26.5,84),2.3,4),4)
    d=smin(d,ell(X,(19.5,2,89),(3,6,8)),2); d=np.maximum(d,-(ell(X,(8,-24,95),(5.5,4,3.6)))); d=smin(d,ell(P,(0,-21.5,76),(6,3,2.4)),2)
    return np.maximum(d,-z)
def torus(P):
    x,y,z=P; q=np.sqrt(x*x+y*y)-34; return np.sqrt(q*q+(z-13)**2)-13
B={'owl':(owl,(-40,-35,0),(40,30,108),1.5),'cat':(cat,(-34,-38,0),(48,46,100),1.5),'chair':(chair,(-38,-46,0),(38,46,120),1.6),'vase':(vase,(-48,-48,0),(48,48,120),1.9),'bust':(bust,(-52,-32,0),(52,30,122),1.4),'torus':(torus,(-50,-50,0),(50,50,28),1.7)}
C=np.array([[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1]])
TT=[(0,5,1,6),(0,1,2,6),(0,2,3,6),(0,3,7,6),(0,7,4,6),(0,4,5,6)]
def make(n):
    f,lo,hi,h=B[n]; h*=float(os.environ.get('HK','2.15')); lo=np.array(lo)-2.37*h; hi=np.array(hi)+2.3*h; ax=[np.arange(lo[i],hi[i],h) for i in range(3)]
    G=np.meshgrid(*ax,indexing='ij'); V=f(G); V=np.where(np.abs(V)<.12*h,np.where(V>0,.12*h,-.12*h),V); s=V.shape; ID=np.arange(V.size).reshape(s); v=V.ravel(); P=np.stack([g.ravel() for g in G],1)
    c=[ID[a:s[0]-1+a,b:s[1]-1+b,d:s[2]-1+d].ravel() for a,b,d in C]; tr=[]
    for t in TT:
        T=np.stack([c[i] for i in t],1); ins=v[T]<0; k=ins.sum(1)
        for m in range(1,15):
            q=[i for i in range(4) if m>>i&1]; o=[i for i in range(4) if not m>>i&1]; r=T[(ins==[(m>>i&1)==1 for i in range(4)]).all(1)]
            if not len(r): continue
            E=lambda a,b:np.stack([r[:,a],r[:,b]],1)
            if len(q)==1: L=[[E(q[0],o[0]),E(q[0],o[1]),E(q[0],o[2])]]
            elif len(q)==3: L=[[E(q[0],o[0]),E(q[1],o[0]),E(q[2],o[0])]]
            else: a,b,cc,d=E(q[0],o[0]),E(q[0],o[1]),E(q[1],o[1]),E(q[1],o[0]); L=[[a,b,cc],[a,cc,d]]
            for l in L:
                X=np.stack(l,1); p=P[X[...,0]]; w=P[X[...,1]]; x=p+(w-p)*(v[X[...,0]]/(v[X[...,0]]-v[X[...,1]]))[...,None]
                N=np.cross(x[:,1]-x[:,0],x[:,2]-x[:,0]); fl=(N*(P[r[:,o[0]]]-P[r[:,q[0]]])).sum(1)<0; X[fl]=X[fl][:,::-1]; tr.append(X)
    X=np.concatenate(tr); key=np.sort(X,2); k=key[...,0]*V.size+key[...,1]; u,inv=np.unique(k,return_inverse=True); F=inv.reshape(-1,3); a,b=u//V.size,u%V.size
    p=P[a]+(P[b]-P[a])*(v[a]/(v[a]-v[b]))[:,None]
    # even out the point spacing (tangential smoothing), keep the flat base
    z0=p[:,2].min(); 
    e=np.unique(np.sort(np.concatenate([F[:,[0,1]],F[:,[1,2]],F[:,[2,0]]]),1),axis=0)
    from numpy import add
    for _ in range(12):
        for lam in (.5,-.52):
            S_=np.zeros_like(p); cn=np.zeros(len(p)); add.at(S_,e[:,0],p[e[:,1]]); add.at(S_,e[:,1],p[e[:,0]]); add.at(cn,e.ravel(),1); p=p+lam*(S_/cn[:,None]-p)
    p[:,2]-=p[:,2].min(); T3=p[F]
    N=np.cross(T3[:,1]-T3[:,0],T3[:,2]-T3[:,0]); N/=np.linalg.norm(N,axis=1)[:,None]+1e-12
    open(f'{D}/{n}.stl','w').write('solid '+n+'\n'+''.join('facet normal %.5f %.5f %.5f\nouter loop\n'%tuple(q)+''.join('vertex %.4f %.4f %.4f\n'%tuple(w) for w in t)+'endloop\nendfacet\n' for q,t in zip(N,T3))+'endsolid '+n+'\n')
    ed=np.concatenate([F[:,[0,1]],F[:,[1,2]],F[:,[2,0]]]); kk=ed[:,0]*len(p)+ed[:,1]; rr=ed[:,1]*len(p)+ed[:,0]
    return n,len(F),'closed' if len(np.unique(kk))==len(kk) and np.isin(kk,rr).all() else 'OPEN'
if __name__=='__main__':
    with ProcessPoolExecutor(4) as ex:
        for r in ex.map(make,sys.argv[1:] or list(B)): print(*r)
