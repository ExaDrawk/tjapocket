package com.drawk.tjapocket

import com.drawk.tjapocket.core.Side
import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.core.twoPlayerPartner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

/** 2P course pairing: NORMAL pairs with EX and vice versa; BOTH is shared. */
class TwoPlayerPartnerTest {
    private fun song() = TjaParser.parse(
        """
        TITLE:Pair Song
        BPM:120
        COURSE:Oni
        SIDE:normal
        #START
        1111,
        #END
        COURSE:Oni
        SIDE:ex
        #START
        2111,
        #END
        COURSE:Hard
        #START
        1111,
        #END
        """.trimIndent(),
        "pair.tja"
    )

    @Test fun normalCoursePairsWithItsExSibling() {
        val song = song()
        val started = song.courses.first { it.side == Side.NORMAL }
        val partner = twoPlayerPartner(song.courses, started)
        assertEquals(Side.EX, partner.side)
        assertSame(song.courses[1], partner)
    }

    @Test fun exCoursePairsWithItsNormalSibling() {
        val song = song()
        val started = song.courses.first { it.side == Side.EX }
        assertEquals(Side.NORMAL, twoPlayerPartner(song.courses, started).side)
    }

    @Test fun bothCourseIsSharedByBothPlayers() {
        val song = song()
        val hard = song.courses.first { it.side == Side.BOTH }
        assertSame(hard, twoPlayerPartner(song.courses, hard))
    }

    @Test fun sideCoursesPlayAloneWhenTheSiblingIsMissing() {
        val song = TjaParser.parse(
            """
            TITLE:Solo Side
            BPM:120
            COURSE:Oni
            SIDE:ex
            #START
            1111,
            #END
            """.trimIndent(),
            "solo.tja"
        )
        val started = song.courses.single()
        assertSame(started, twoPlayerPartner(song.courses, started))
    }
}
