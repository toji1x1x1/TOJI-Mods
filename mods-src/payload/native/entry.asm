; The jump at the game's entry lands here, with the stack as Windows gave it
; (the same shape as Tequila's own `tequila_start`).
extern bridge_run:proc

.code
bridge_entry proc frame
    sub rsp, 28h
    .allocstack 28h
    .endprolog
    call bridge_run
    add rsp, 28h
    jmp rax
bridge_entry endp
end
