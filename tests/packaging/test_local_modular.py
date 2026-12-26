import hashlib, io, json, sys, tempfile, unittest
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tools/modular"))
from materialize import materialize,RUNTIME,SHADER,PIN_SHA

class FrozenComponents(unittest.TestCase):
    def test_selective_cache_and_recovery(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            blobs={name:name.encode() for name in RUNTIME+SHADER}
            pin={"repository":"dreamkinRU/drmLLMstudio","tag":"preview-modular-v0.1.20-745","sourceSha":PIN_SHA,
                 "assets":{n:{"size":len(b),"sha256":hashlib.sha256(b).hexdigest()} for n,b in blobs.items()}}
            pinfile=root/"pin.json"; pinfile.write_text(json.dumps(pin))
            calls=[]
            def opener(url,timeout):
                name=url.rsplit("/",1)[1]; calls.append(name); return io.BytesIO(blobs[name])
            cache=root/"cache"; output=root/"out"
            materialize(pinfile,cache,output,"runtime",opener)
            self.assertEqual(calls,RUNTIME); self.assertFalse((output/SHADER[0]).exists())
            materialize(pinfile,cache,output,"shader",opener)
            self.assertEqual(calls,RUNTIME+SHADER)
            (output/SHADER[0]).write_bytes(b"tamper")
            materialize(pinfile,cache,output,"shader",opener)
            self.assertEqual(calls,RUNTIME+SHADER)
            self.assertEqual((output/SHADER[0]).read_bytes(),blobs[SHADER[0]])
            (cache/RUNTIME[0]).write_bytes(b"tamper")
            materialize(pinfile,cache,output,"runtime",opener)
            self.assertEqual(calls,RUNTIME+SHADER+[RUNTIME[0]])
            self.assertEqual((output/RUNTIME[0]).read_bytes(),blobs[RUNTIME[0]])
            self.assertRaises(ValueError, materialize,pinfile,root/"bad",root/"badout","shader",lambda url,timeout:io.BytesIO(b"x"))

if __name__=="__main__": unittest.main()
