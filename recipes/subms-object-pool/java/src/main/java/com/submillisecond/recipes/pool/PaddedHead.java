package com.submillisecond.recipes.pool;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;

// The JVM lays out superclass fields before subclass fields, so the head word
// lands between two 128-byte runs of padding and shares a line with nothing
// that another thread writes. The same layout trick JCTools uses.

abstract class HeadPadLeft {
    long p00, p01, p02, p03, p04, p05, p06, p07;
    long p08, p09, p10, p11, p12, p13, p14, p15;
}

abstract class HeadWord extends HeadPadLeft {
    static final VarHandle HEAD;

    static {
        try {
            HEAD = MethodHandles.lookup().findVarHandle(HeadWord.class, "head", long.class);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    long head;
}

abstract class PaddedHead extends HeadWord {
    long q00, q01, q02, q03, q04, q05, q06, q07;
    long q08, q09, q10, q11, q12, q13, q14, q15;
}
