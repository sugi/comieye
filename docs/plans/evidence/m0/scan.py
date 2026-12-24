import os,sqlite3,sys,time
d=sys.argv[1]
if not os.path.isdir(d):
    for i in range(500):
        os.makedirs(f"{d}/{i:03}")
        for j in range(200): open(f"{d}/{i:03}/作品 {i} 第{j}巻.zip","w").close()
db=sqlite3.connect(d+".db"); db.execute("drop table if exists b"); db.execute("create table b(path text primary key,size,mtime)")
def walk(p):
    for e in os.scandir(p):
        if e.is_dir(): yield from walk(e.path)
        else: s=e.stat(); yield e.path,s.st_size,s.st_mtime_ns
db.executemany("insert into b values(?,?,?)",walk(d)); db.commit()
for _ in range(3):
    t=time.time(); known={p:(s,m) for p,s,m in db.execute("select * from b")}; n=sum(known.get(p)!=(s,m) for p,s,m in walk(d)); print(len(known),"rows, changed",n,f"{time.time()-t:.2f} s, warm cache")
