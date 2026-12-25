# -*- coding: utf-8 -*-
import re, sys, collections
for f in sys.argv[1:]:
    s = open(f, encoding='utf-8').read()
    vb = re.search(r'viewBox="([^"]+)"', s)
    print(f, 'viewBox', vb.group(1) if vb else None)
    print('  paths', s.count('<path'), 'fills', collections.Counter(re.findall(r'fill="([^"]+)"', s)).most_common(8))