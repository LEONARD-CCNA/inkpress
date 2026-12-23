---
title: Reading an error message
tags: [debugging, habits]
---

Read the first line, then the last line, then find the first file name that's yours. Most of the rest is how the program got there.

## The first line

It says what went wrong. Believe it. "Connection refused" means something answered and said no, which is different from a timeout.

## The line that's yours

A stack trace lists every call. Skip the libraries and stop at your own file:

```text
File "/usr/lib/python3/json/decoder.py", line 355
File "/home/leo/shop/prices.py", line 12    <- start here
```

### When none of it is yours

Then the value you passed in is the suspect. Print it.

## Search last

By the time you've read it properly you often don't need to.
